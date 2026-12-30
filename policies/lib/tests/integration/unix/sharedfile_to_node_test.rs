use crate::integration::{end_test, get_lib_path, init_test};
use crate::testlib::method_test_suite::MethodTestSuite;
use crate::testlib::method_to_test::method;
use std::fs::{self, File};
use std::time::{Duration, SystemTime};

/// The directory of the shared file may be writable by other users, a signature found there must not be used.
#[test]
fn it_should_ignore_a_signature_next_to_the_shared_file() {
    let workdir = init_test();
    let file_path = workdir.path().join("shared.txt");
    let signature_path = workdir.path().join("shared.txt.sign");
    let marker_path = workdir.path().join("marker");

    fs::write(&file_path, "content").unwrap();
    // The signature needs to be newer than the file to be considered up to date
    File::options()
        .write(true)
        .open(&file_path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(60))
        .unwrap();
    let signature = format!(
        "header=rudder-signature-v1\nhash_value=x;touch {};:\n",
        marker_path.display()
    );
    fs::write(&signature_path, &signature).unwrap();

    let tested_method = &method(
        "sharedfile_to_node",
        &[
            "73570beb-2d4a-43d2-8ffc-f84a6817849c",
            "shared.txt",
            file_path.to_str().unwrap(),
            "1 day",
        ],
    )
    .enforce();

    let r = MethodTestSuite::new()
        .when(tested_method)
        .execute(get_lib_path(), workdir.path().to_path_buf());

    assert!(
        !marker_path.exists(),
        "The content of the signature file should not be executed"
    );
    assert_eq!(
        fs::read_to_string(&signature_path).unwrap(),
        signature,
        "Files next to the shared file should not be modified"
    );
    // There is no policy server to send the file to
    r.assert_conditions_are_defined(vec!["sharedfile_to_node_shared_txt_error".to_string()]);

    end_test(workdir);
}
