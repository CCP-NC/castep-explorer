use std::path::PathBuf;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_castep-outputs"))
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/inputs")
        .join(name)
}

#[test]
fn parses_every_fixture_extension_to_json() {
    for name in [
        "test.err",
        "test.bands",
        "test.cell",
        "test.param",
        "test.md",
        "test.phonon",
        "test.phonon_dos",
        "test.castep",
        "test.magres",
        "test.elastic",
        "test.efield",
        "test.tddft",
        "test.ts",
        "test.hug",
        "test.xrd_sf",
        "test.epme",
        "test.den_fmt",
        "test.pot_fmt",
        "test.elf_fmt",
        "test.chdiff_fmt",
        "test.cst_esp",
        "test.epme_bin",
    ] {
        let out = bin().arg(fixture(name)).output().expect("run cli");
        assert!(
            out.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
        assert!(
            v.get("data").is_some() && v.get("warnings").is_some(),
            "{name}"
        );
    }
}

#[test]
fn format_override_and_compact() {
    let out = bin()
        .args(["--compact", "--format", "md"])
        .arg(fixture("test.md"))
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).lines().count(), 1);
}

#[test]
fn errors_exit_nonzero() {
    let out = bin().arg("does-not-exist.err").output().unwrap();
    assert!(!out.status.success());
    let out = bin()
        .arg(fixture("test.err"))
        .args(["--format", "nope"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let out = bin().output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn castep_filters_flag() {
    let out = bin()
        .arg(fixture("test.castep"))
        .args(["--filters", "CELL", "--compact"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v["data"][0].get("build_info").is_none());
}
