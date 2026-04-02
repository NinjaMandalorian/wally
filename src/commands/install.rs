use std::collections::BTreeSet;

use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use crossterm::style::{Attribute, Color, SetAttribute, SetForegroundColor};
use indicatif::{ProgressBar, ProgressStyle};

use structopt::StructOpt;
use walkdir::WalkDir;

use crate::installation::InstallationContext;
use crate::lockfile::Lockfile;
use crate::manifest::{Manifest, MANIFEST_FILE_NAME};
use crate::package_id::PackageId;
use crate::package_source::{PackageSource, PackageSourceMap, Registry, TestRegistry};
use crate::resolution::resolve;

use super::utils::{generate_dependency_changes, render_update_difference};
use super::GlobalOptions;

/// Install all of the dependencies of this project.
#[derive(Debug, StructOpt)]
pub struct InstallSubcommand {
    /// Path to the project to install dependencies for.
    #[structopt(long = "project-path", default_value = ".")]
    pub project_path: PathBuf,

    /// Flag to error if the lockfile does not match with the latest dependencies.
    #[structopt(long = "locked")]
    pub locked: bool,

    /// Recursively install dependencies for all projects containing a `wally.toml`.
    #[structopt(long = "recursive")]
    pub recursive: bool,
}

impl InstallSubcommand {
    pub fn run(self, global: GlobalOptions) -> anyhow::Result<()> {
        if !self.recursive {
            return Self::install_one_project(&self.project_path, self.locked, &global);
        }

        let project_paths = Self::discover_recursive_projects(&self.project_path)?;

        if project_paths.is_empty() {
            anyhow::bail!(
                "No '{}' manifest files were found in {}",
                MANIFEST_FILE_NAME,
                self.project_path.display()
            );
        }

        let mut errors = Vec::new();

        for project_path in project_paths {
            if let Err(err) = Self::install_one_project(&project_path, self.locked, &global) {
                errors.push((project_path, err));
            }
        }

        if errors.is_empty() {
            return Ok(());
        }

        let mut output = String::new();
        output.push_str("Some projects failed during recursive install:\n");

        for (project_path, err) in errors {
            output.push_str(&format!("- {}: {}\n", project_path.display(), err));
        }

        anyhow::bail!(output);
    }

    fn discover_recursive_projects(project_path: &Path) -> anyhow::Result<Vec<PathBuf>> {
        let mut projects = Vec::new();

        if project_path.join(MANIFEST_FILE_NAME).is_file() {
            projects.push(project_path.to_path_buf());
        }

        for entry in WalkDir::new(project_path)
            .min_depth(1)
            .into_iter()
            .filter_entry(Self::should_descend)
        {
            let entry = entry?;

            if !entry.file_type().is_dir() {
                continue;
            }

            let entry_path = entry.path();
            if entry_path.join(MANIFEST_FILE_NAME).is_file() {
                projects.push(entry_path.to_path_buf());
            }
        }

        projects.sort();
        projects.dedup();

        Ok(projects)
    }

    fn should_descend(entry: &walkdir::DirEntry) -> bool {
        if !entry.file_type().is_dir() {
            return true;
        }

        let name = entry.file_name().to_string_lossy();

        if name.starts_with('.') {
            return false;
        }

        !matches!(name.as_ref(), "Packages" | "node_modules" | "target")
    }

    fn install_one_project(
        project_path: &Path,
        locked: bool,
        global: &GlobalOptions,
    ) -> anyhow::Result<()> {
        let manifest = Manifest::load(project_path)
            .with_context(|| format!("failed to load manifest in {}", project_path.display()))?;

        let lockfile =
            Lockfile::load(project_path)?.unwrap_or_else(|| Lockfile::from_manifest(&manifest));

        let default_registry: Box<PackageSource> = if global.test_registry {
            Box::new(PackageSource::TestRegistry(TestRegistry::new(
                &manifest.package.registry,
            )))
        } else {
            Box::new(PackageSource::Registry(Registry::from_registry_spec(
                &manifest.package.registry,
            )?))
        };

        let mut package_sources = PackageSourceMap::new(default_registry);
        package_sources.add_fallbacks()?;

        let try_to_use = lockfile.as_ids().collect();

        let progress = ProgressBar::new(0).with_style(
            ProgressStyle::with_template("{spinner:.cyan}{wide_msg}")?.tick_chars("⠁⠈⠐⠠⠄⠂ "),
        );

        progress.enable_steady_tick(Duration::from_millis(100));

        if locked {
            progress.println(format!(
                "{} Verifying {}lockfile is up-to-date...",
                SetForegroundColor(Color::DarkGreen),
                SetForegroundColor(Color::Reset)
            ));

            let latest_graph = resolve(&manifest, &BTreeSet::new(), &package_sources)?;

            if try_to_use != latest_graph.activated {
                progress.finish_and_clear();

                let old_dependencies = &try_to_use;

                let changes =
                    generate_dependency_changes(old_dependencies, &latest_graph.activated);
                let mut error_output = Vec::new();

                writeln!(
                    error_output,
                    "{} The Lockfile is out of date and wasn't changed due to --locked{}",
                    SetForegroundColor(Color::Yellow),
                    SetForegroundColor(Color::Reset)
                )?;

                render_update_difference(&changes, &mut error_output)?;

                writeln!(
                    error_output,
                    "{}{} Suggestion{}{} try running wally update",
                    SetAttribute(Attribute::Bold),
                    SetForegroundColor(Color::DarkGreen),
                    SetForegroundColor(Color::Reset),
                    SetAttribute(Attribute::Reset)
                )?;

                anyhow::bail!(String::from_utf8(error_output)
                    .expect("output from render_update_difference should always be utf-8"));
            }

            progress.println(format!(
                "{}   Verified {}lockfile is up-to-date...{}",
                SetForegroundColor(Color::DarkGreen),
                SetForegroundColor(Color::Green),
                SetForegroundColor(Color::Reset)
            ));
        }

        progress.println(format!(
            "{} Resolving {}packages...",
            SetForegroundColor(Color::DarkGreen),
            SetForegroundColor(Color::Reset)
        ));

        let resolved = resolve(&manifest, &try_to_use, &package_sources)?;

        progress.println(format!(
            "{}   Resolved {}{} dependencies",
            SetForegroundColor(Color::DarkGreen),
            SetForegroundColor(Color::Reset),
            resolved.activated.len() - 1
        ));

        let new_lockfile = Lockfile::from_resolve(&resolved);
        new_lockfile.save(project_path)?;

        progress.println(format!(
            "{}  Generated {}lockfile",
            SetForegroundColor(Color::DarkGreen),
            SetForegroundColor(Color::Reset)
        ));

        progress.set_message(format!(
            "{}  Cleaning {}package destination...",
            SetForegroundColor(Color::DarkGreen),
            SetForegroundColor(Color::Reset)
        ));
        let root_package_id = PackageId::new(manifest.package.name, manifest.package.version);
        let installation = InstallationContext::new(
            project_path,
            manifest.place.shared_packages,
            manifest.place.server_packages,
        );

        installation.clean()?;
        progress.println(format!(
            "{}    Cleaned {}package destination",
            SetForegroundColor(Color::DarkGreen),
            SetForegroundColor(Color::Reset)
        ));
        progress.finish_and_clear();

        installation.install(package_sources, root_package_id, resolved)?;

        Ok(())
    }
}
