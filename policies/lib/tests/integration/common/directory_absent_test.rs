// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

use crate::integration::{end_test, get_lib_path, init_test};
use crate::testlib::given::Given;
use crate::testlib::method_test_suite::MethodTestSuite;
use crate::testlib::method_to_test::{MethodStatus, method};

#[test]
fn it_succeeds_when_the_directory_is_missing_in_enforce_mode() {
    let workdir = init_test();
    let dir = workdir.path().join("missing_dir");
    let dir_path = dir.to_string_lossy().into_owned();

    let tested_method = &method("directory_absent", &[&dir_path, "false"]).enforce();
    let r = MethodTestSuite::new()
        .when(tested_method)
        .execute(get_lib_path(), workdir.path().to_path_buf());
    r.assert_legacy_result_conditions(tested_method, vec![MethodStatus::Success]);
    r.assert_log_v4_result_conditions(tested_method, MethodStatus::Success);
    assert!(!dir.exists());
    end_test(workdir);
}

#[test]
fn it_succeeds_when_the_directory_is_missing_in_audit_mode() {
    let workdir = init_test();
    let dir = workdir.path().join("missing_dir");
    let dir_path = dir.to_string_lossy().into_owned();

    let tested_method = &method("directory_absent", &[&dir_path, "false"]).audit();
    let r = MethodTestSuite::new()
        .when(tested_method)
        .execute(get_lib_path(), workdir.path().to_path_buf());
    r.assert_legacy_result_conditions(tested_method, vec![MethodStatus::Success]);
    r.assert_log_v4_result_conditions(tested_method, MethodStatus::Success);
    end_test(workdir);
}

#[test]
fn it_repairs_by_removing_an_empty_directory_in_enforce_mode() {
    let workdir = init_test();
    let dir = workdir.path().join("empty_dir");
    let dir_path = dir.to_string_lossy().into_owned();

    let tested_method = &method("directory_absent", &[&dir_path, "false"]).enforce();
    let r = MethodTestSuite::new()
        .given(Given::directory_present(&dir_path))
        .when(tested_method)
        .execute(get_lib_path(), workdir.path().to_path_buf());
    r.assert_legacy_result_conditions(tested_method, vec![MethodStatus::Repaired]);
    r.assert_log_v4_result_conditions(tested_method, MethodStatus::Repaired);
    assert!(
        !dir.exists(),
        "The directory '{}' should have been removed by the method execution",
        dir.display()
    );
    end_test(workdir);
}

#[test]
fn it_errors_and_keeps_an_empty_directory_in_audit_mode() {
    let workdir = init_test();
    let dir = workdir.path().join("empty_dir");
    let dir_path = dir.to_string_lossy().into_owned();

    let tested_method = &method("directory_absent", &[&dir_path, "false"]).audit();
    let r = MethodTestSuite::new()
        .given(Given::directory_present(&dir_path))
        .when(tested_method)
        .execute(get_lib_path(), workdir.path().to_path_buf());
    r.assert_legacy_result_conditions(tested_method, vec![MethodStatus::Error]);
    r.assert_log_v4_result_conditions(tested_method, MethodStatus::Error);
    assert!(
        dir.is_dir(),
        "The directory '{}' should NOT have been removed in audit mode",
        dir.display()
    );
    end_test(workdir);
}

#[test]
fn it_errors_and_keeps_a_non_empty_directory_when_not_recursive() {
    let workdir = init_test();
    let dir = workdir.path().join("non_empty_dir");
    let dir_path = dir.to_string_lossy().into_owned();
    let file = dir.join("file");
    let file_path = file.to_string_lossy().into_owned();

    let tested_method = &method("directory_absent", &[&dir_path, "false"]).enforce();
    let r = MethodTestSuite::new()
        .given(Given::directory_present(&dir_path))
        .given(Given::file_present(&file_path, "content"))
        .when(tested_method)
        .execute(get_lib_path(), workdir.path().to_path_buf());
    r.assert_legacy_result_conditions(tested_method, vec![MethodStatus::Error]);
    r.assert_log_v4_result_conditions(tested_method, MethodStatus::Error);
    assert!(
        file.exists(),
        "The content of '{}' should NOT have been removed without recursive",
        dir.display()
    );
    end_test(workdir);
}

#[test]
fn it_repairs_by_removing_a_non_empty_directory_when_recursive() {
    let workdir = init_test();
    let dir = workdir.path().join("non_empty_dir");
    let dir_path = dir.to_string_lossy().into_owned();
    let sub_dir = dir.join("sub_dir");
    let sub_dir_path = sub_dir.to_string_lossy().into_owned();
    let file = sub_dir.join("file");
    let file_path = file.to_string_lossy().into_owned();

    let tested_method = &method("directory_absent", &[&dir_path, "true"]).enforce();
    let r = MethodTestSuite::new()
        .given(Given::directory_present(&dir_path))
        .given(Given::directory_present(&sub_dir_path))
        .given(Given::file_present(&file_path, "content"))
        .when(tested_method)
        .execute(get_lib_path(), workdir.path().to_path_buf());
    r.assert_legacy_result_conditions(tested_method, vec![MethodStatus::Repaired]);
    r.assert_log_v4_result_conditions(tested_method, MethodStatus::Repaired);
    assert!(
        !dir.exists(),
        "The directory '{}' and its content should have been removed",
        dir.display()
    );
    end_test(workdir);
}

#[test]
// Windows only skips the removal in audit mode for an empty directory: with
// recursive=true, a non-empty directory is removed in audit mode.
#[cfg_attr(feature = "test-windows", should_panic)] // Todo bug fix
fn it_errors_and_keeps_a_non_empty_directory_in_audit_mode_when_recursive() {
    let workdir = init_test();
    let dir = workdir.path().join("non_empty_dir");
    let dir_path = dir.to_string_lossy().into_owned();
    let file = dir.join("file");
    let file_path = file.to_string_lossy().into_owned();

    let tested_method = &method("directory_absent", &[&dir_path, "true"]).audit();
    let r = MethodTestSuite::new()
        .given(Given::directory_present(&dir_path))
        .given(Given::file_present(&file_path, "content"))
        .when(tested_method)
        .execute(get_lib_path(), workdir.path().to_path_buf());
    assert!(
        file.exists(),
        "The content of '{}' should NOT have been removed in audit mode",
        dir.display()
    );
    r.assert_legacy_result_conditions(tested_method, vec![MethodStatus::Error]);
    r.assert_log_v4_result_conditions(tested_method, MethodStatus::Error);
    end_test(workdir);
}

#[test]
fn it_is_idempotent() {
    let workdir = init_test();
    let dir = workdir.path().join("empty_dir");
    let dir_path = dir.to_string_lossy().into_owned();

    let initial_call = &method("directory_absent", &[&dir_path, "false"]).enforce();
    let tested_method = &method("directory_absent", &[&dir_path, "false"]).enforce();
    let r = MethodTestSuite::new()
        .given(Given::directory_present(&dir_path))
        .given(Given::method_call(initial_call))
        .when(tested_method)
        .execute(get_lib_path(), workdir.path().to_path_buf());
    r.assert_legacy_result_conditions(
        tested_method,
        vec![MethodStatus::Repaired, MethodStatus::Success],
    );
    r.assert_log_v4_result_conditions(tested_method, MethodStatus::Success);
    assert!(!dir.exists());
    end_test(workdir);
}
