use rgine_module_api::*;

fn normalized(value: Value) -> Result<Value, String> {
    let mut state = StateV1::new(value);
    state.normalize().map_err(|error| error.to_string())?;
    Ok(state.into_value())
}

#[test]
fn numbers_survive_a_browser_save() {
    let value = normalized(json!({"a": 2.0, "b": [-0.0, 1.5, -3], "c": MAX_INTEGER})).unwrap();
    assert_eq!(
        value.to_string(),
        r#"{"a":2,"b":[0,1.5,-3],"c":9007199254740991}"#
    );
    let error = normalized(json!({"a": MAX_INTEGER + 1})).unwrap_err();
    assert!(error.contains("53 bits"), "{error}");
}

#[test]
fn states_have_a_shape_size_and_depth() {
    assert!(
        normalized(json!([1]))
            .unwrap_err()
            .contains("must be an object")
    );
    // {"a":"..."} adds eight bytes to the text.
    let text = |size: usize| json!({"a": "x".repeat(size - 8)});
    assert!(normalized(text(MAX_STATE_BYTES)).is_ok());
    assert!(
        normalized(text(MAX_STATE_BYTES + 1))
            .unwrap_err()
            .contains("the limit is")
    );
    let nested = |levels: usize| (1..levels).fold(json!({}), |inner, _| json!({"a": inner}));
    assert!(normalized(nested(MAX_STATE_DEPTH)).is_ok());
    assert!(
        normalized(nested(MAX_STATE_DEPTH + 1))
            .unwrap_err()
            .contains("nests")
    );
}

#[test]
fn a_tick_accepts_a_fixed_number_of_commands() {
    let mut output = TickOutputV1::state(json!({}));
    for _ in 0..MAX_COMMANDS {
        output.request_checkpoint().unwrap();
    }
    assert_eq!(
        output.request_checkpoint().unwrap_err().code,
        "too-many-commands"
    );
}

#[test]
fn random_numbers_and_math_are_fixed() {
    let mut random = RandomV1::new(0);
    // Reference values of SplitMix64.
    assert_eq!(random.next_u64(), 0xe220_a839_7b1d_cdaf);
    assert_eq!(random.next_u64(), 0x6e78_9e6a_a1b9_65f4);
    assert_eq!(random.below(0), 0);
    assert!((0..1000).all(|_| random.below(6) < 6 && (0. ..1.).contains(&random.unit())));
    assert_eq!(math::sinf(1.).to_bits(), 0x3f57_6aa4);
    assert_eq!(math::sin(1.).to_bits(), 0x3fea_ed54_8f09_0cee);
}
