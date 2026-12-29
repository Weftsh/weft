#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| weft_fuzz::ssh::ssh_log_lines(data));
