use super::*;
use std::collections::HashMap;

fn base() -> HashMap<String, String> {
    HashMap::from([
        ("--font-family".to_string(), "Inter, sans-serif".to_string()),
        ("--space-sm".to_string(), "8px".to_string()),
        ("--bg-main".to_string(), "#0c0c0c".to_string()),
        ("--bg-card".to_string(), "#16161a".to_string()),
        ("--text-primary".to_string(), "#f0f0f2".to_string()),
        ("--text-secondary".to_string(), "#b8b8c0".to_string()),
        ("--text-muted".to_string(), "#a0a0aa".to_string()),
        ("--accent".to_string(), "#ffffff".to_string()),
        ("--border-color".to_string(), "#414148".to_string()),
        (
            "--shadow-sm".to_string(),
            "0 1px 3px rgba(0,0,0,0.4)".to_string(),
        ),
    ])
}

fn palette() -> Vec<Rgb> {
    vec![
        Rgb {
            r: 190,
            g: 70,
            b: 45,
        },
        Rgb {
            r: 20,
            g: 22,
            b: 26,
        },
        Rgb {
            r: 240,
            g: 220,
            b: 190,
        },
        Rgb {
            r: 80,
            g: 120,
            b: 90,
        },
    ]
}

#[test]
fn only_color_values_change() {
    let base = base();
    let derived = derive_colors(&base, &palette());

    assert_eq!(derived.get("--font-family"), base.get("--font-family"));
    assert_eq!(derived.get("--space-sm"), base.get("--space-sm"));
    assert_ne!(derived.get("--bg-main"), base.get("--bg-main"));
    assert_ne!(derived.get("--accent"), base.get("--accent"));
    assert_eq!(derived.len(), base.len());
}

#[test]
fn derived_text_meets_wcag_aa() {
    let derived = derive_colors(&base(), &palette());
    let background = Rgb::from_hex(&derived["--bg-main"]).expect("hex");
    for key in ["--text-primary", "--text-secondary", "--text-muted"] {
        let foreground = Rgb::from_hex(&derived[key]).expect("hex");
        assert!(
            contrast(foreground, background) >= AA_CONTRAST,
            "{key} no alcanza AA"
        );
    }
    let accent = Rgb::from_hex(&derived["--accent"]).expect("hex");
    assert!(contrast(accent, background) >= UI_CONTRAST);
}

#[test]
fn light_base_stays_light() {
    let mut base = base();
    base.insert("--color-scheme".to_string(), "light".to_string());
    base.insert("--bg-main".to_string(), "#f5f5f5".to_string());
    let derived = derive_colors(&base, &palette());
    let background = Rgb::from_hex(&derived["--bg-main"]).expect("hex");
    assert!(background.luminance() > 0.5);
}

#[test]
fn kmeans_is_deterministic() {
    let pixels: Vec<Rgb> = (0..4096u32)
        .map(|index| Rgb {
            r: (index % 256) as u8,
            g: ((index * 7) % 256) as u8,
            b: ((index * 13) % 256) as u8,
        })
        .collect();
    let first = kmeans(&pixels);
    let second = kmeans(&pixels);
    assert_eq!(first, second);
    assert!(!first.is_empty() && first.len() <= CLUSTERS);
}

#[test]
fn cache_key_depends_on_content() {
    assert_eq!(cache_key(b"same", true), cache_key(b"same", true));
    assert_ne!(cache_key(b"one", true), cache_key(b"two", true));
    assert_ne!(cache_key(b"same", true), cache_key(b"same", false));
}
