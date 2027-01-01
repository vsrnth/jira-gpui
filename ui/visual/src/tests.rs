use super::*;

#[test]
fn diff_marks_changed_pixels_and_rejects_scale_changes() -> Result<()> {
    let original = RgbaImage::new(2, 2);
    let mut changed = original.clone();
    changed.put_pixel(1, 0, Rgba([16, 32, 64, 255]));
    assert_eq!(highlight(&original, &mut changed)?, 1);
    assert_eq!(changed[(1, 0)], Rgba([255, 0, 100, 255]));
    assert_ne!(changed[(0, 0)], changed[(1, 0)]);
    assert!(highlight(&original, &mut RgbaImage::new(1, 1)).is_err());
    Ok(())
}

#[test]
fn comparison_requires_complete_fresh_captures_but_allows_source_edits() -> Result<()> {
    // Synthetic solids and single-pixel changes only. No desktop or NSH installation.
    let root = env::temp_dir().join(format!("jira-visual-test-{}", std::process::id()));
    fs::create_dir(&root)?;
    let before = root.join("before/wide");
    let result = root.join("result/wide");
    fs::create_dir_all(&before)?;
    fs::create_dir_all(&result)?;
    let inputs = json!([{"path":"app.rs","sha256":"new"}]);
    let compare_wide = || compare(&root, &["wide"], "macos", &inputs);
    assert!(compare_wide().is_err());

    for (id, w, h) in cases("wide") {
        let mut image = RgbaImage::from_pixel(w, h, Rgba([255; 4]));
        let file = format!("{id}.png");
        let path = before.join(&file);
        if id == "wide-light-720x900" {
            image.save(&path)?;
            assert!(screenshot(&path, w, h).is_err());
            assert!(receipt(&before, "wide", "macos", &inputs, "before").is_err());
        }
        image.put_pixel(0, 0, Rgba([0, 0, 0, 255]));
        image.save(&path)?;
        fs::copy(&path, result.join(&file))?;
    }
    let reference = receipt(&before, "wide", "macos", &json!(["old"]), "before")?;
    fs::write(before.join(RECEIPT), serde_json::to_vec(&reference)?)?;
    let record = || -> Result<()> {
        let current = receipt(&result, "wide", "macos", &inputs, "result")?;
        fs::write(result.join(RECEIPT), serde_json::to_vec(&current)?)?;
        Ok(())
    };
    record()?;
    compare_wide()?;
    assert!(compare(&root, &["wide"], "macos", &json!(["newer"])).is_err());

    let path = result.join("wide-light-720x900.png");
    assert!(screenshot(&path, 1360, 800).is_err());
    let mut updated = image::open(&path)?.into_rgba8();
    updated.put_pixel(1, 1, Rgba([64; 4]));
    updated.save(&path)?;
    assert!(compare_wide().is_err()); // The recorded image hash is stale.
    record()?;
    assert!(compare_wide().is_err()); // The image is valid but visibly different.
    assert!(root.join("diff/wide/wide-light-720x900.png").is_file());
    fs::remove_file(path)?;
    assert!(compare_wide().is_err());
    fs::remove_dir_all(root)?;
    Ok(())
}
