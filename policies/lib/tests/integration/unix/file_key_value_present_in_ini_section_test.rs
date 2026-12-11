// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

use crate::integration::{end_test, get_lib_path, init_test};
use crate::testlib::given::Given;
use crate::testlib::method_test_suite::MethodTestSuite;
use crate::testlib::method_to_test::{MethodStatus, method};

const METHOD: &str = "file_key_value_present_in_ini_section";

fn check(
    initial: &str,
    key: &str,
    value: &str,
    audit: bool,
    status: fn() -> MethodStatus,
    expected: &str,
) {
    let workdir = init_test();
    let file_path = workdir.path().join("test_file.ini");
    let file_str = file_path.to_str().unwrap();

    let m = method(METHOD, &[file_str, "User", key, value]);
    let tested_method = &if audit { m.audit() } else { m.enforce() };

    let r = MethodTestSuite::new()
        .given(Given::file_present(file_str, initial))
        .when(tested_method)
        .execute(get_lib_path(), workdir.path().to_path_buf());

    r.assert_legacy_result_conditions(tested_method, vec![status()]);
    r.assert_log_v4_result_conditions(tested_method, status());
    assert_eq!(std::fs::read_to_string(file_str).unwrap(), expected);

    end_test(workdir);
}

// Bug #30089: the section header is the last line of the file. CFEngine used to refuse
// the empty region after the header, leave the file untouched and report success.
#[test]
fn it_should_add_the_key_when_the_section_header_is_the_last_line() {
    check(
        "[User]\n",
        "Icon",
        "/var/lib/AccountsService/icons/aurelie",
        false,
        || MethodStatus::Repaired,
        "[User]\nIcon=/var/lib/AccountsService/icons/aurelie\n",
    );
}

// Bug #30089, same situation in audit mode: must not report a missing key as compliant.
#[test]
fn it_should_report_an_error_in_audit_mode_when_the_section_header_is_the_last_line() {
    check(
        "[User]\n",
        "Icon",
        "/x",
        true,
        || MethodStatus::Error,
        "[User]\n",
    );
}

#[test]
fn it_should_add_the_key_before_trailing_empty_lines() {
    check(
        "[User]\n\n",
        "Icon",
        "/x",
        false,
        || MethodStatus::Repaired,
        "[User]\nIcon=/x\n\n",
    );
}

#[test]
fn it_should_add_the_key_after_the_last_key_of_the_section() {
    check(
        "[User]\nLanguage=fr\n\n[Other]\nk=v\n",
        "Icon",
        "/x",
        false,
        || MethodStatus::Repaired,
        "[User]\nLanguage=fr\nIcon=/x\n\n[Other]\nk=v\n",
    );
}

#[test]
fn it_should_keep_the_key_inside_its_section_when_followed_by_another_section() {
    check(
        "[User]\n[Other]\nk=v\n",
        "Icon",
        "/x",
        false,
        || MethodStatus::Repaired,
        "[User]\nIcon=/x\n[Other]\nk=v\n",
    );
}

#[test]
fn it_should_succeed_when_the_key_is_already_correct() {
    check(
        "[User]\nIcon=/x\n",
        "Icon",
        "/x",
        false,
        || MethodStatus::Success,
        "[User]\nIcon=/x\n",
    );
}

#[test]
fn it_should_succeed_in_audit_mode_when_the_key_is_already_correct() {
    check(
        "[User]\nIcon=/x\n",
        "Icon",
        "/x",
        true,
        || MethodStatus::Success,
        "[User]\nIcon=/x\n",
    );
}

#[test]
fn it_should_fix_a_wrong_value() {
    check(
        "[User]\nIcon=/old\n",
        "Icon",
        "/x",
        false,
        || MethodStatus::Repaired,
        "[User]\nIcon=/x\n",
    );
}

#[test]
fn it_should_uncomment_a_commented_key() {
    check(
        "[User]\n#Icon=/old\n",
        "Icon",
        "/x",
        false,
        || MethodStatus::Repaired,
        "[User]\nIcon=/x\n",
    );
}

#[test]
fn it_should_not_touch_the_same_key_in_another_section() {
    check(
        "[Other]\nIcon=/old\n[User]\n",
        "Icon",
        "/x",
        false,
        || MethodStatus::Repaired,
        "[Other]\nIcon=/old\n[User]\nIcon=/x\n",
    );
}

// Two keys set one after the other in a section that only
// has its header. Both must be written, in the order of the method calls.
#[test]
fn it_should_add_several_keys_in_order_when_the_section_header_is_the_last_line() {
    let workdir = init_test();
    let file_path = workdir.path().join("test_file.ini");
    let file_str = file_path.to_str().unwrap();

    let icon = &method(METHOD, &[file_str, "User", "Icon", "/x"]).enforce();
    let system = &method(METHOD, &[file_str, "User", "SystemAccount", "false"]).enforce();

    let r = MethodTestSuite::new()
        .given(Given::file_present(file_str, "[User]\n"))
        .when(icon)
        .when(system)
        .execute(get_lib_path(), workdir.path().to_path_buf());

    // both calls share the same legacy result conditions (same path)
    r.assert_legacy_result_conditions(icon, vec![MethodStatus::Repaired]);
    r.assert_log_v4_result_conditions(icon, MethodStatus::Repaired);
    r.assert_log_v4_result_conditions(system, MethodStatus::Repaired);
    assert_eq!(
        std::fs::read_to_string(file_str).unwrap(),
        "[User]\nIcon=/x\nSystemAccount=false\n"
    );

    end_test(workdir);
}

#[test]
fn it_should_create_the_file_with_the_section_and_the_key() {
    let workdir = init_test();
    let file_path = workdir.path().join("test_file.ini");
    let file_str = file_path.to_str().unwrap();

    let tested_method = &method(METHOD, &[file_str, "User", "Icon", "/x"]).enforce();

    let r = MethodTestSuite::new()
        .given(Given::file_absent(file_str))
        .when(tested_method)
        .execute(get_lib_path(), workdir.path().to_path_buf());

    r.assert_legacy_result_conditions(tested_method, vec![MethodStatus::Repaired]);
    r.assert_log_v4_result_conditions(tested_method, MethodStatus::Repaired);
    // the method creates the file with the header and an empty line: ignore trailing empty lines
    let content = std::fs::read_to_string(file_str).unwrap();
    assert_eq!(content.trim_end_matches('\n'), "[User]\nIcon=/x");

    end_test(workdir);
}

#[test]
fn it_should_treat_the_key_as_a_literal_and_not_as_a_regex() {
    check(
        "[User]\naxb=old\n",
        "a.b",
        "x",
        false,
        || MethodStatus::Repaired,
        "[User]\naxb=old\na.b=x\n",
    );
}

// `dontchange` is a regular value. The stdlib bundle silently skipped keys whose value
// was the literal `dontchange`, and the method reported success without writing it.
#[test]
fn it_should_write_the_value_dontchange_like_any_other_value() {
    check(
        "[User]\n",
        "Icon",
        "dontchange",
        false,
        || MethodStatus::Repaired,
        "[User]\nIcon=dontchange\n",
    );
}
