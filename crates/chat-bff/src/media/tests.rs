use super::*;

fn model(output: &[&str], capabilities: &Value) -> Value {
    json!({
        "id": "m", "input_modalities": ["text", "image"], "output_modalities": output,
        "capabilities": capabilities,
    })
}

#[test]
fn knows_what_a_model_can_do() {
    use Ability::{Chat, EditImage, MakeImage, MakeVideo, Mask, See};
    let nothing = Value::Null;
    for (model, expected) in [
        (json!({"id": "old"}), &[Chat][..]),
        (model(&["text"], &nothing), &[Chat, See]),
        (model(&["image"], &nothing), &[MakeImage, EditImage]),
        (
            model(&["image"], &json!({"image_generation": true})),
            &[MakeImage],
        ),
        (
            model(
                &["image"],
                &json!({"image_generation": false, "image_edit": true}),
            ),
            &[EditImage],
        ),
        (
            model(&["image"], &json!({"image_edit": true, "mask": true})),
            &[EditImage, Mask],
        ),
        (
            model(&["image"], &json!({"image_edit": true, "mask": false})),
            &[EditImage],
        ),
        (model(&["video"], &nothing), &[MakeVideo]),
        // Pictures out of a video.
        (
            model(&["image", "video"], &json!({"video_generation": true})),
            &[MakeImage, MakeVideo],
        ),
        (
            model(&["image", "video"], &json!({"image_from_video": true})),
            &[MakeImage],
        ),
        (model(&["audio"], &nothing), &[]),
    ] {
        assert_eq!(abilities(&model), expected, "{model}");
    }
}

#[test]
fn checks_orders() {
    let order = |fields: Value| {
        let mut order = json!({"kind": "image", "model": "m"});
        for (name, value) in fields.as_object().unwrap() {
            order[name] = value.clone();
        }
        serde_json::from_value::<Order>(order).unwrap()
    };
    for (fields, text, pictures, expected) in [
        (json!({}), "a", 0, true),
        (json!({}), "", 1, true),
        (json!({"size": "1024x768", "n": 4}), "a", 0, true),
        (json!({"n": 0}), "a", 0, false),
        (json!({"n": 5}), "a", 0, false),
        (json!({"size": "big"}), "a", 0, false),
        (json!({"size": "1x99999"}), "a", 0, false),
        (json!({"seconds": 5}), "a", 0, false),
        (json!({"kind": "video", "seconds": 5}), "a", 1, true),
        (json!({"kind": "video"}), "", 1, false),
        (json!({"kind": "video"}), "a", 2, false),
        (json!({"kind": "video", "seconds": 0}), "a", 0, false),
        (json!({"kind": "video", "n": 2}), "a", 0, false),
    ] {
        assert_eq!(
            order(fields.clone()).fits(text, pictures),
            expected,
            "{fields}"
        );
    }
}

#[test]
fn the_content_decides_about_the_type() {
    let named = |content: &[u8]| picture("a", content.to_vec()).map(|file| file.name);
    assert_eq!(named(b"\x89PNG\r\n\x1a\n.").as_deref(), Some("a.png"));
    assert_eq!(named(b"\xff\xd8\xff.").as_deref(), Some("a.jpg"));
    assert_eq!(named(b"RIFF....WEBP").as_deref(), Some("a.webp"));
    assert_eq!(named(b"<svg onload='x'>"), None);
    assert_eq!(named(b""), None);
    assert_eq!(video(b"....ftypisom".to_vec()).mime, "video/mp4");
    assert_eq!(video(b"\x1a\x45\xdf\xa3".to_vec()).name, "video.webm");
    assert_eq!(video(b"<html>".to_vec()).mime, "application/octet-stream");
}
