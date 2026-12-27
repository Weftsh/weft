//! What a property of an event is written as, for each thing it is made of.

use super::*;

#[test]
fn writes_words_numbers_and_ids_as_they_are() {
    let server = ServerId::parse("srv_1").unwrap();
    let project = ProjectId::parse("prj_shop").unwrap();
    let written = [
        (Property::from("no_answer"), "no_answer"),
        (Property::from(503_u16), "503"),
        (Property::from(u64::MAX), "18446744073709551615"),
        (Property::from(true), "true"),
        (Property::from(12.5), "12.5"),
        (Property::from(100.0), "100"),
        (Property::from(&server), "srv_1"),
        (Property::from(&project), "prj_shop"),
        (Property::outside(Outside::Feedback, "it is slow"), "it is slow"),
    ];
    for (property, text) in written {
        assert_eq!(property.as_str(), text);
    }
}

#[test]
fn writes_cents_as_dollars_with_both_their_digits() {
    for (cents, text) in [(0, "0.00"), (5, "0.05"), (500, "5.00"), (2_900, "29.00"), (123_456, "1234.56")] {
        assert_eq!(Property::money(cents).as_str(), text);
    }
}

#[test]
fn writes_a_teams_id_with_24_characters_however_small_its_number() {
    assert_eq!(Property::from(AnalyticsId::new(0xab)).as_str(), "anon_0000000000000000000000ab");
    let largest = u128::from_str_radix("faba32f2f6a3989a24b65c06", 16).unwrap();
    assert_eq!(AnalyticsId::new(largest).to_string(), "anon_faba32f2f6a3989a24b65c06");
}
