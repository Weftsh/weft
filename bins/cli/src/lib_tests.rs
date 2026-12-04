use super::read_value;

#[test]
fn reads_a_value_from_standard_input_without_its_line_ending() {
    for (input, value) in [("s3cret\n", "s3cret"), ("s3cret\r\n", "s3cret"), ("two\nlines\n", "two\nlines")] {
        assert_eq!(read_value(&mut input.as_bytes()).unwrap(), value);
    }
}
