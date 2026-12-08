use super::{now_millis, read_value, run_at};

#[test]
fn reads_a_value_from_standard_input_without_its_line_ending() {
    for (input, value) in [("s3cret\n", "s3cret"), ("s3cret\r\n", "s3cret"), ("two\nlines\n", "two\nlines")] {
        assert_eq!(read_value(&mut input.as_bytes()).unwrap(), value);
    }
}

#[test]
fn runs_a_command_at_the_time_it_is_given_and_goes_back_to_the_wall_clock_after() {
    let seen = std::cell::Cell::new(None);
    // Asked for its settings as it runs; a closed port, so it fails at once.
    let env = |key: &str| {
        seen.set(Some(now_millis()));
        (key == "WEFT_API_URL").then(|| "http://127.0.0.1:9".to_owned())
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let argv = ["weft", "projects", "list"].map(str::to_owned);
    run_at(1_000, argv, env, &mut &b""[..], &mut out, &mut err, &|_| Err("no router".to_owned()));
    assert_eq!(seen.get(), Some(1_000));
    // 2020 or later: the wall clock again.
    assert!(now_millis() > 1_577_836_800_000, "{}", now_millis());
}
