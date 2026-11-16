use super::*;

#[test]
fn desktop_preference_preserves_future_shapes_and_omits_the_default() {
    let defaults = crate::config::Config::default();
    assert_eq!(defaults.apps_on_desktop(), !available());
    let table: toml::Table =
        toml::from_str(&String::from_utf8(defaults.to_bytes().unwrap()).unwrap()).unwrap();
    assert!(!table.contains_key("agent_apps_on_desktop"));
    let mut future = crate::config::Config::parse("agent_apps_on_desktop = 'future'\n").unwrap();
    assert_eq!(future.agent_apps_on_desktop, None);
    let table: toml::Table =
        toml::from_str(&String::from_utf8(future.to_bytes().unwrap()).unwrap()).unwrap();
    assert_eq!(table["agent_apps_on_desktop"].as_str(), Some("future"));
    future.agent_apps_on_desktop = Some(true);
    future.unknown.forget_agent_apps();
    let table: toml::Table =
        toml::from_str(&String::from_utf8(future.to_bytes().unwrap()).unwrap()).unwrap();
    assert_eq!(table["agent_apps_on_desktop"].as_bool(), Some(true));
}

#[test]
fn a_remote_capture_preserves_the_exact_image_bytes() {
    let frame = Frame {
        window: 42,
        width: 2,
        height: 3,
        png: Arc::new(vec![0, 128, 255]),
    };
    let wire = serde_json::to_value(&frame).unwrap();
    assert_eq!(wire["png"], "AID/");
    let read: Frame = serde_json::from_value(wire).unwrap();
    assert_eq!(read.png.as_slice(), frame.png.as_slice());
    assert_eq!((read.window, read.width, read.height), (42, 2, 3));
}
