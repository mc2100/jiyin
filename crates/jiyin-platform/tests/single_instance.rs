use jiyin_platform::single_instance;

#[test]
fn one_copy_at_a_time() {
    let first = single_instance();
    assert!(first.is_some(), "the first copy takes the name");
    assert!(single_instance().is_none(), "a second copy finds it taken");
    drop(first);
    assert!(
        single_instance().is_some(),
        "the name is free once the first copy ends"
    );
}
