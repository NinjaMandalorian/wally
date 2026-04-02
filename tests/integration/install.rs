use super::temp_project::TempProject;
use libwally::{Args, GlobalOptions, InstallSubcommand, Subcommand};
use std::path::Path;

#[test]
fn minimal() {
    run_install_test("minimal");
}

#[test]
fn one_dependency() {
    run_install_test("one-dependency");
}

#[test]
fn transitive_dependency() {
    run_install_test("transitive-dependency");
}

#[test]
fn private_with_public_dependency() {
    run_install_test("private-with-public-dependency");
}

#[test]
fn dev_dependency() {
    run_install_test("dev-dependency");
}

#[test]
fn dev_dependency_also_required_as_non_dev() {
    run_install_test("dev-dependency-also-required-as-non-dev");
}

#[test]
fn cross_realm_dependency() {
    run_install_test("cross-realm-dependency");
}

#[test]
fn cross_realm_explicit_dependency() {
    run_install_test("cross-realm-explicit-dependency");
}

#[test]
fn manifest_links() {
    run_install_test("manifest-links");
}

#[test]
fn locked_pass() {
    let result = run_locked_install("diamond-graph/root/latest");

    assert!(result.is_ok(), "Should pass without any problems");
}

#[test]
fn locked_catches_dated_packages() {
    let result = run_locked_install("diamond-graph/root/dated");
    assert!(result.is_err(), "Should fail!");
}

#[test]
fn recursive_install_installs_root_and_subprojects() {
    let source_project = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/test-projects",))
        .join("recursive-install-success");

    let project = TempProject::new(&source_project).unwrap();

    Args {
        global: GlobalOptions {
            test_registry: true,
            ..Default::default()
        },
        subcommand: Subcommand::Install(InstallSubcommand {
            project_path: project.path().to_owned(),
            locked: false,
            recursive: true,
        }),
    }
    .run()
    .unwrap();

    assert!(
        project.path().join("wally.lock").is_file(),
        "Root project should be installed"
    );
    assert!(
        project.path().join("subprojects/one/wally.lock").is_file(),
        "First subproject should be installed"
    );
    assert!(
        project.path().join("subprojects/two/wally.lock").is_file(),
        "Second subproject should be installed"
    );

    assert!(
        !project
            .path()
            .join(".ignored/hidden-project/wally.lock")
            .exists(),
        "Hidden directories should be ignored"
    );
    assert!(
        !project
            .path()
            .join("node_modules/ignored-project/wally.lock")
            .exists(),
        "node_modules should be ignored"
    );
    assert!(
        !project
            .path()
            .join("Packages/ignored-project/wally.lock")
            .exists(),
        "Packages should be ignored"
    );
    assert!(
        !project
            .path()
            .join("target/ignored-project/wally.lock")
            .exists(),
        "target should be ignored"
    );
}

#[test]
fn recursive_install_collects_all_errors() {
    let source_project = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/test-projects",))
        .join("recursive-install-failure");

    let project = TempProject::new(&source_project).unwrap();

    let result = Args {
        global: GlobalOptions {
            test_registry: true,
            ..Default::default()
        },
        subcommand: Subcommand::Install(InstallSubcommand {
            project_path: project.path().to_owned(),
            locked: false,
            recursive: true,
        }),
    }
    .run();

    assert!(
        result.is_err(),
        "Recursive install should fail for invalid projects"
    );

    let err_text = result.unwrap_err().to_string();

    assert!(
        err_text.contains("bad-one") && err_text.contains("bad-two"),
        "Failure output should include all failing projects"
    );
    assert!(
        project.path().join("subprojects/good/wally.lock").is_file(),
        "Good subproject should still be installed when others fail"
    );
}

fn run_locked_install(name: &str) -> Result<(), anyhow::Error> {
    let source_project =
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/test-projects",)).join(name);

    let project = TempProject::new(&source_project).unwrap();

    Args {
        global: GlobalOptions {
            test_registry: true,
            ..Default::default()
        },
        subcommand: Subcommand::Install(InstallSubcommand {
            project_path: project.path().to_owned(),
            locked: true,
            recursive: false,
        }),
    }
    .run()
}

fn run_install_test(name: &str) -> TempProject {
    let source_project =
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/test-projects",)).join(name);

    let project = TempProject::new(&source_project).unwrap();

    let args = Args {
        global: GlobalOptions {
            test_registry: true,
            ..Default::default()
        },
        subcommand: Subcommand::Install(InstallSubcommand {
            project_path: project.path().to_owned(),
            locked: false,
            recursive: false,
        }),
    };

    args.run().unwrap();

    assert_dir_snapshot!(project.path());
    project
}
