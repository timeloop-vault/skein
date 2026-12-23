use super::*;
#[test]
fn default_table_parses_and_normalizes() {
    let p = Pricing::load(None).unwrap();
    assert!(p.rate("claude-fable-5-1").is_some());
    assert!(p.rate("claude-haiku-4.5").is_some());
    assert!(p.rate("github-copilot/claude-opus-5").is_some());
    assert!(p.rate("claude-sonnet-4-5-20250929").is_some());
    assert!(p.rate("qwen3.8-27b").is_none());
    assert_eq!(p.resolve("opus").as_deref(), Some("claude-opus-5-6"));
    assert_eq!(p.resolve("nope"), None);
}

#[test]
fn opus_and_sonnet_5_5_and_5_6_are_priced() {
    let p = Pricing::load(None).unwrap();
    assert_eq!(p.resolve("opus").as_deref(), Some("claude-opus-5-6"));
    assert_eq!(p.resolve("sonnet").as_deref(), Some("claude-sonnet-5-6"));
    let cache_read = Usage {
        cache_read: 1_000_000,
        ..Default::default()
    };
    let output = Usage {
        output: 1_000_000,
        ..Default::default()
    };
    for (model, read_usd, output_usd) in [
        ("claude-opus-5-6", 0.20, 20.0),
        ("claude-opus-5-5", 0.20, 20.0),
        ("claude-sonnet-5-6", 0.10, 10.0),
        ("claude-sonnet-5-5", 0.10, 10.0),
    ] {
        assert_eq!(p.resolve(model).as_deref(), Some(model));
        assert!((p.usd_claude(model, &cache_read).unwrap() - read_usd).abs() < 1e-9);
        assert!((p.usd_claude(model, &output).unwrap() - output_usd).abs() < 1e-9);
    }
}

#[test]
fn fable_cache_read_is_the_documented_exception() {
    let p = Pricing::load(None).unwrap();
    let u = Usage {
        cache_read: 1_000_000,
        ..Default::default()
    };
    assert!((p.usd_claude("claude-fable-5-1", &u).unwrap() - 0.25).abs() < 1e-9);
    assert!((p.usd_claude("claude-opus-5", &u).unwrap() - 0.50).abs() < 1e-9);
}

#[test]
fn fable_5_2_is_priced_with_cheap_cache_read() {
    let p = Pricing::load(None).unwrap();
    assert!(p.rate("claude-fable-5-2").is_some());
    assert_eq!(p.resolve("fable").as_deref(), Some("claude-fable-5-2"));
    let u = Usage {
        cache_read: 1_000_000,
        ..Default::default()
    };
    assert!((p.usd_claude("claude-fable-5-2", &u).unwrap() - 0.20).abs() < 1e-9);
}

#[test]
fn ttl_split_is_used_when_present() {
    let r = Rate {
        input: 10.0,
        cache_write_5m: 12.5,
        cache_write_1h: 20.0,
        cache_read: 0.25,
        output: 50.0,
        long_context: None,
    };
    let split = Usage {
        cache_creation: 1_000_000,
        cache_creation_1h: 1_000_000,
        ..Default::default()
    };
    let unsplit = Usage {
        cache_creation: 1_000_000,
        ..Default::default()
    };
    assert!((usd_for(&r, &split) - 20.0).abs() < 1e-9);
    assert!((usd_for(&r, &unsplit) - 12.5).abs() < 1e-9);
}

#[test]
fn haiku_5_5_resolves_and_tiers_per_request() {
    let p = Pricing::load(None).unwrap();
    for name in ["claude-haiku-5-5", "claude-haiku-5-5-20261001", "haiku"] {
        assert_eq!(
            p.resolve(name).as_deref(),
            Some("claude-haiku-5-5"),
            "{name}"
        );
    }
    assert_eq!(
        p.resolve("claude-haiku-4-5").as_deref(),
        Some("claude-haiku-4-5")
    );
    let m = "claude-haiku-5-5";
    let small = Usage {
        input: 1_000,
        cache_read: 50_000,
        output: 1_000_000,
        ..Default::default()
    };
    let want = (1_000.0 * 0.10 + 50_000.0 * 0.01 + 1_000_000.0 * 0.50) / 1e6;
    assert!((p.usd_claude(m, &small).unwrap() - want).abs() < 1e-9);
    let big = Usage {
        cache_read: 150_000,
        ..Default::default()
    };
    assert!((p.usd_claude(m, &big).unwrap() - 150_000.0 * 0.05 / 1e6).abs() < 1e-12);
    // Exactly 100_000 stays on the base rate; 100_001 tips over.
    let edge = Usage {
        input: 1,
        cache_read: 99_999,
        ..Default::default()
    };
    assert!((p.usd_claude(m, &edge).unwrap() - (0.10 + 99_999.0 * 0.01) / 1e6).abs() < 1e-12);
    let over = Usage {
        input: 1,
        cache_read: 100_000,
        ..Default::default()
    };
    assert!((p.usd_claude(m, &over).unwrap() - (0.50 + 100_000.0 * 0.05) / 1e6).abs() < 1e-12);
    let writes = Usage {
        cache_creation: 100_001,
        cache_creation_1h: 100_001,
        ..Default::default()
    };
    assert!((p.usd_claude(m, &writes).unwrap() - 100_001.0 * 1.00 / 1e6).abs() < 1e-12);
    // Aggregated paths stay on the base tier.
    assert!((p.usd_claude_base(m, &big).unwrap() - 150_000.0 * 0.01 / 1e6).abs() < 1e-12);
    assert!(
        (p.usd_tokens_base(m, 0, 0, 150_000, 0).unwrap() - 150_000.0 * 0.01 / 1e6).abs() < 1e-12
    );
}

#[test]
fn embedded_table_parses_once() {
    let p = Pricing::embedded();
    assert!(!p.models.is_empty());
    assert!(std::ptr::eq(p, Pricing::embedded()));
}

#[test]
fn load_reads_a_path_and_names_the_failure() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("pricing.toml");
    assert!(matches!(
        Pricing::load(Some(&file)),
        Err(PricingError::Read { .. })
    ));
    std::fs::write(&file, "not toml [").unwrap();
    assert!(matches!(
        Pricing::load(Some(&file)),
        Err(PricingError::Parse(_))
    ));
    std::fs::write(
        &file,
        "[models.\"m\"]\ninput = 1\ncache_write_5m = 2.0\ncache_write_1h = 3.0\ncache_read = 4.0\noutput = 5.0\n",
    )
    .unwrap();
    let p = Pricing::load(Some(&file)).unwrap();
    assert!(p.rate("m").is_some());
    assert!(p.aliases.is_empty());
}

#[test]
fn normalize_pairs() {
    for (id, want) in [
        ("claude-opus-4-7-20250514", "claude-opus-4-7"),
        (" Claude-Haiku-4.5 ", "claude-haiku-4-5"),
        ("github-copilot/claude-opus-5", "claude-opus-5"),
        ("a/b/claude-sonnet-5.6-20261201", "claude-sonnet-5-6"),
        ("claude-opus-5-2025051", "claude-opus-5-2025051"),
        ("-20250514", "-20250514"),
        ("", ""),
    ] {
        assert_eq!(Pricing::normalize(id), want, "{id}");
    }
}

#[test]
fn normalize_survives_non_ascii_at_the_cut() {
    // Nine bytes from the end falls inside the two-byte 'é'.
    let id = "modelé12345678";
    assert!(!id.is_char_boundary(id.len() - 9));
    assert_eq!(Pricing::normalize(id), id);
    assert_eq!(short_name(id), id);
    assert_eq!(Pricing::normalize("módel-20250514"), "módel");
}

#[test]
fn short_name_covers_every_id_in_the_table() {
    let want = [
        ("claude-fable-5", "fable 5"),
        ("claude-fable-5-1", "fable 5.1"),
        ("claude-fable-5-2", "fable 5.2"),
        ("claude-haiku-4-5", "haiku 4.5"),
        ("claude-haiku-5-5", "haiku 5.5"),
        ("claude-mythos-5-1", "mythos 5.1"),
        ("claude-mythos-5-2", "mythos 5.2"),
        ("claude-opus-4-5", "opus 4.5"),
        ("claude-opus-4-6", "opus 4.6"),
        ("claude-opus-4-7", "opus 4.7"),
        ("claude-opus-4-8", "opus 4.8"),
        ("claude-opus-5", "opus 5"),
        ("claude-opus-5-5", "opus 5.5"),
        ("claude-opus-5-6", "opus 5.6"),
        ("claude-sonnet-4-5", "sonnet 4.5"),
        ("claude-sonnet-4-6", "sonnet 4.6"),
        ("claude-sonnet-5", "sonnet 5"),
        ("claude-sonnet-5-5", "sonnet 5.5"),
        ("claude-sonnet-5-6", "sonnet 5.6"),
    ];
    let got: Vec<(&str, String)> = Pricing::embedded()
        .models
        .keys()
        .map(|id| (id.as_str(), short_name(id)))
        .collect();
    let want: Vec<(&str, String)> = want.iter().map(|&(i, s)| (i, s.to_owned())).collect();
    assert_eq!(got, want);
}

#[test]
fn short_name_of_reported_ids() {
    for (id, want) in [
        ("claude-opus-4-7-20250514", "opus 4.7"),
        ("claude-fable-5-1", "fable 5.1"),
        ("claude-opus-5", "opus 5"),
        ("github-copilot/claude-haiku-4.5", "haiku 4.5"),
    ] {
        assert_eq!(short_name(id), want, "{id}");
    }
}

#[test]
fn short_name_passes_other_ids_through() {
    for id in [
        "",
        "opus",
        "qwen3.8-27b",
        "github-copilot/GPT-5.4",
        "claude-3-5-sonnet-20241022",
        "claude-opus",
        "claude-opus-5-5-1",
        "claude-opus-5-fast",
        "claude--5",
        "Claude-Opus-Latest",
    ] {
        assert_eq!(short_name(id), id);
    }
}

#[test]
fn unknown_model_has_no_price() {
    let p = Pricing::embedded();
    let m = "qwen3.8-27b";
    let u = Usage {
        input: 1_000,
        ..Default::default()
    };
    let t = Tokens {
        input: 1_000,
        ..Default::default()
    };
    assert!(p.rate(m).is_none());
    assert_eq!(p.usd_claude(m, &u), None);
    assert_eq!(p.usd_claude_base(m, &u), None);
    assert_eq!(p.usd_tokens(m, 1_000, 0, 0, 0), None);
    assert_eq!(p.usd_tokens_base(m, 1_000, 0, 0, 0), None);
    assert_eq!(p.usd_opencode(m, &t), None);
}

#[test]
fn every_alias_resolves() {
    let p = Pricing::embedded();
    assert!(!p.aliases.is_empty());
    for alias in p.aliases.keys() {
        let key = p.resolve(alias).unwrap();
        assert!(p.models.contains_key(&key), "{alias}");
    }
}

#[test]
fn opencode_tokens_are_one_request_without_reasoning() {
    let p = Pricing::embedded();
    let m = "claude-haiku-5-5";
    let t = Tokens {
        input: 1,
        output: 1_000,
        reasoning: 5_000,
        cache_read: 60_000,
        cache_write: 40_000,
    };
    // 100_001 prompt tokens: the long-context tier.
    let want = (0.50 + 40_000.0 * 0.625 + 60_000.0 * 0.05 + 1_000.0 * 2.50) / 1e6;
    assert!((p.usd_opencode(m, &t).unwrap() - want).abs() < 1e-12);
}
