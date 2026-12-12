// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Removed global-parameter syntaxes in conditions and method parameters fail the compilation.
//!
//! In its own test binary because the user error count of `compiler` is process-wide: a technique
//! that fails to read would make the other tests of the same binary fail.

use std::path::PathBuf;

use rudderc::{
    compiler::{get_user_error_count, read_technique},
    frontends::read_methods,
};

const TEST_METHODS: &str = "tests/lib/common/30_generic_methods";

const TECHNIQUE: &str = r#"
id: removed_global_parameters
name: Removed global parameters
version: '1.0'
category: ncf_techniques
items:
  - id: 0e5a2b62-5d0a-4d6a-9d76-7b1a3f8e2c01
    name: Block
    condition: some_other_conditions_${rudder_parameters.foo}_for_test_purposes
    items:
      - id: 0e5a2b62-5d0a-4d6a-9d76-7b1a3f8e2c02
        name: Method
        condition: ${rudder.parameters[foo]}
        method: command_execution
        params:
          command: echo "may run"
      - id: 0e5a2b62-5d0a-4d6a-9d76-7b1a3f8e2c03
        name: Agent-side parameter
        method: command_execution
        params:
          command: echo "${rudder_parameters.bar}"
      - id: 0e5a2b62-5d0a-4d6a-9d76-7b1a3f8e2c04
        name: Server-side parameter
        method: command_execution
        params:
          command: echo "${rudder.parameters[bar]}"
"#;

#[test]
fn it_refuses_global_parameters_in_conditions_and_parameters() {
    let methods = read_methods(&[PathBuf::from(TEST_METHODS)]).unwrap();
    assert!(read_technique(methods, TECHNIQUE, true).is_err());
    // block condition, method condition, and one parameter for each syntax
    assert_eq!(get_user_error_count(), 4);
}
