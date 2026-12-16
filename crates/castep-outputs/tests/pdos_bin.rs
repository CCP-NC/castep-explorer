use castep_outputs::bin_parsers::pdos_bin::{
    parse_pdos_bin_bytes, parse_pdos_bin_reader, PdosBinData,
};
use castep_outputs::{parse_auto_bytes, FileFormat, ParseError, ParseOptions, ParsedFile};

/// One big-endian Fortran record with a 4-byte marker.
fn record(body: &[u8]) -> Vec<u8> {
    let m = (body.len() as u32).to_be_bytes();
    [&m[..], body, &m[..]].concat()
}

fn ints(vals: &[i32]) -> Vec<u8> {
    vals.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn reals(vals: &[f64]) -> Vec<u8> {
    vals.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn header_records(nk: i32, ns: i32, norb: i32, max_eig: i32) -> Vec<u8> {
    let mut title = b"Synthetic pdos".to_vec();
    title.resize(80, b' ');
    let n = norb as usize;
    [
        record(&reals(&[1.0])),
        record(&title),
        record(&ints(&[nk])),
        record(&ints(&[ns])),
        record(&ints(&[norb])),
        record(&ints(&[max_eig])),
        record(&ints(&(0..n as i32).map(|i| 1 + i / 2).collect::<Vec<_>>())),
        record(&ints(&vec![1; n])),
        record(&ints(&(0..n as i32).map(|i| i % 2).collect::<Vec<_>>())),
    ]
    .concat()
}

fn kpoint_head(index: i32, pos: [f64; 3]) -> Vec<u8> {
    record(&[ints(&[index]), reals(&pos)].concat())
}

/// Weight of band `ib` of orbital `io` at `(ik, is)`; distinct for every entry.
fn weight(ik: usize, is: usize, ib: usize, io: usize) -> f64 {
    (ik * 1000 + is * 100 + ib * 10 + io) as f64 / 7.0
}

/// 2 k-points, 2 spins, 3 orbitals, up to 4 bands; `(ik = 1, is = 1)` has only 2 bands.
fn synthetic() -> Vec<u8> {
    let (nk, ns, norb, max_eig) = (2_usize, 2_usize, 3_usize, 4_usize);
    let mut data = header_records(nk as i32, ns as i32, norb as i32, max_eig as i32);
    for ik in 0..nk {
        data.extend(kpoint_head(ik as i32 + 1, [0.25 * ik as f64, 0.5, -0.125]));
        for is in 0..ns {
            let n = if ik == 1 && is == 1 { 2 } else { max_eig };
            data.extend(record(&ints(&[is as i32 + 1])));
            data.extend(record(&ints(&[n as i32])));
            for ib in 0..n {
                let row: Vec<f64> = (0..norb).map(|io| weight(ik, is, ib, io)).collect();
                data.extend(record(&reals(&row)));
            }
        }
    }
    data
}

fn parse(data: &[u8]) -> castep_outputs::ParseOutput<PdosBinData> {
    parse_pdos_bin_bytes(data, &ParseOptions::default()).unwrap()
}

#[test]
fn parses_synthetic_file() {
    let out = parse(&synthetic());
    assert!(out.warnings.is_empty());
    let d = out.data;
    assert_eq!(d.version, 1.0);
    assert_eq!(d.header, "Synthetic pdos");
    assert_eq!((d.num_kpoints, d.num_spins), (2, 2));
    assert_eq!((d.num_popn_orb, d.max_eigenvalues), (3, 4));
    assert_eq!(d.species, vec![1, 1, 2]);
    assert_eq!(d.ion, vec![1, 1, 1]);
    assert_eq!(d.am_channel, vec![0, 1, 0]);
    assert_eq!(d.kpoint_indices, vec![1, 2]);
    assert_eq!(d.kpoints, vec![[0.0, 0.5, -0.125], [0.25, 0.5, -0.125]]);
    assert_eq!(d.num_eigenvalues, vec![4, 4, 4, 2]);
    assert_eq!(d.weights.len(), 2 * 2 * 4 * 3);
    for ik in 0..2 {
        for is in 0..2 {
            let n = d.num_eigenvalues[ik * 2 + is];
            for ib in 0..4 {
                for io in 0..3 {
                    let got = d.weights[((ik * 2 + is) * 4 + ib) * 3 + io];
                    let want = if ib < n { weight(ik, is, ib, io) } else { 0.0 };
                    assert_eq!(got, want, "ik={ik} is={is} ib={ib} io={io}");
                }
            }
        }
    }
}

#[test]
fn reader_and_auto_dispatch_agree() {
    let bytes = synthetic();
    let from_reader = parse_pdos_bin_reader(&bytes[..], &ParseOptions::default()).unwrap();
    assert_eq!(from_reader.data, parse(&bytes).data);

    let auto = parse_auto_bytes("Si2.PDOS_BIN", &bytes, &ParseOptions::default()).unwrap();
    assert!(matches!(auto.data, ParsedFile::PdosBin(ref d) if *d == from_reader.data));
    assert_eq!(
        FileFormat::from_filename("a/b.pdos_bin"),
        Some(FileFormat::PdosBin)
    );
    assert!(FileFormat::PdosBin.is_binary());
}

#[test]
fn little_endian_is_detected() {
    let be = synthetic();
    // Re-frame every big-endian record as little-endian.
    let mut le = Vec::new();
    let mut pos = 0;
    let mut records: Vec<Vec<u8>> = Vec::new();
    while pos < be.len() {
        let n = u32::from_be_bytes(be[pos..pos + 4].try_into().unwrap()) as usize;
        records.push(be[pos + 4..pos + 4 + n].to_vec());
        pos += n + 8;
    }
    let swap = |body: &[u8], width: usize| -> Vec<u8> {
        body.chunks(width)
            .flat_map(|c| c.iter().rev().copied().collect::<Vec<_>>())
            .collect()
    };
    for (i, body) in records.iter().enumerate() {
        let body = match i {
            1 => body.clone(),
            0 => swap(body, 8),
            i if i >= 9 && body.len() == 28 => [swap(&body[..4], 4), swap(&body[4..], 8)].concat(),
            i if i >= 9 && body.len() % 8 == 0 && body.len() != 4 => swap(body, 8),
            _ => swap(body, 4),
        };
        let m = (body.len() as u32).to_le_bytes();
        le.extend([&m[..], &body, &m[..]].concat());
    }
    assert_eq!(parse(&le).data, parse(&be).data);
}

#[test]
fn truncated_mid_kpoint_keeps_complete_kpoints_with_warning() {
    let full = synthetic();
    for cut in [1, 5, 30, 60] {
        let out = parse(&full[..full.len() - cut]);
        let d = out.data;
        assert_eq!(d.num_kpoints, 1, "cut {cut}");
        assert_eq!(d.kpoints.len(), 1);
        assert_eq!(d.kpoint_indices, vec![1]);
        assert_eq!(d.num_eigenvalues.len(), 2);
        assert_eq!(d.weights.len(), 2 * 4 * 3);
        assert!(!out.warnings.is_empty(), "cut {cut}");
    }
}

#[test]
fn truncated_at_every_byte_never_panics() {
    let full = synthetic();
    let header_len = header_records(2, 2, 3, 4).len();
    for len in 0..full.len() {
        match parse_pdos_bin_bytes(&full[..len], &ParseOptions::default()) {
            Ok(out) => {
                assert!(len >= header_len, "len {len}");
                let d = out.data;
                assert_eq!(d.num_eigenvalues.len(), d.num_kpoints * d.num_spins);
                assert_eq!(
                    d.weights.len(),
                    d.num_kpoints * d.num_spins * d.max_eigenvalues * d.num_popn_orb
                );
            }
            Err(_) => assert!(len < header_len + 1 || len > header_len, "len {len}"),
        }
    }
}

#[test]
fn unreadable_header_is_an_error() {
    let full = synthetic();
    let header_len = header_records(2, 2, 3, 4).len();
    assert!(matches!(
        parse_pdos_bin_bytes(&full[..header_len - 3], &ParseOptions::default()),
        Err(ParseError::UnexpectedEof { .. } | ParseError::Syntax { .. })
    ));
    assert!(parse_pdos_bin_bytes(b"", &ParseOptions::default()).is_err());
    assert!(parse_pdos_bin_bytes(b"not a fortran file", &ParseOptions::default()).is_err());
}

#[test]
fn strict_mode_rejects_truncation() {
    let full = synthetic();
    let strict = ParseOptions {
        strict: true,
        ..ParseOptions::default()
    };
    assert!(parse_pdos_bin_bytes(&full, &strict).is_ok());
    assert!(matches!(
        parse_pdos_bin_bytes(&full[..full.len() - 5], &strict),
        Err(ParseError::StrictDiagnostic { .. })
    ));
}

#[test]
fn corrupt_counts_are_errors_not_panics() {
    let opts = ParseOptions::default();

    // Orbital tables of the wrong length.
    let mut data = header_records(1, 1, 3, 1);
    let tail = data.len() - (record(&ints(&[0; 3])).len() * 3);
    data.truncate(tail);
    data.extend(record(&ints(&[1, 1])));
    data.extend(record(&ints(&[1, 1, 1])));
    data.extend(record(&ints(&[0, 0, 0])));
    assert!(matches!(
        parse_pdos_bin_bytes(&data, &opts),
        Err(ParseError::Syntax { .. })
    ));

    // Invalid spin count.
    let data = header_records(1, 3, 3, 1);
    assert!(matches!(
        parse_pdos_bin_bytes(&data, &opts),
        Err(ParseError::Syntax { .. })
    ));

    // More bands than max_eigenvalues.
    let mut data = header_records(1, 1, 2, 1);
    data.extend(kpoint_head(1, [0.0; 3]));
    data.extend(record(&ints(&[1])));
    data.extend(record(&ints(&[5])));
    assert!(matches!(
        parse_pdos_bin_bytes(&data, &opts),
        Err(ParseError::Syntax { .. })
    ));

    // Wrong weight-row length.
    let mut data = header_records(1, 1, 2, 1);
    data.extend(kpoint_head(1, [0.0; 3]));
    data.extend(record(&ints(&[1])));
    data.extend(record(&ints(&[1])));
    data.extend(record(&reals(&[1.0, 2.0, 3.0])));
    assert!(matches!(
        parse_pdos_bin_bytes(&data, &opts),
        Err(ParseError::Syntax { .. })
    ));

    // A huge max_eigenvalues must not allocate gigabytes of padding.
    let mut data = header_records(1, 1, 2, i32::MAX);
    data.extend(kpoint_head(1, [0.0; 3]));
    data.extend(record(&ints(&[1])));
    data.extend(record(&ints(&[0])));
    assert!(matches!(
        parse_pdos_bin_bytes(&data, &opts),
        Err(ParseError::Syntax { .. })
    ));
}

#[test]
fn zero_kpoints_is_valid() {
    let out = parse(&header_records(0, 1, 3, 4));
    assert!(out.warnings.is_empty());
    assert_eq!(out.data.num_kpoints, 0);
    assert!(out.data.weights.is_empty());
}

fn check_real_file(path: &str) {
    let Ok(bytes) = std::fs::read(path) else {
        eprintln!("skipping {path}: not present");
        return;
    };
    let out = parse(&bytes);
    assert!(out.warnings.is_empty(), "{path}: {:?}", out.warnings);
    let d = out.data;
    assert!(d.num_kpoints > 0 && d.num_popn_orb > 0);
    assert_eq!(d.species.len(), d.num_popn_orb);
    assert_eq!(d.kpoints.len(), d.num_kpoints);
    assert_eq!(d.num_eigenvalues.len(), d.num_kpoints * d.num_spins);
    assert_eq!(
        d.weights.len(),
        d.num_kpoints * d.num_spins * d.max_eigenvalues * d.num_popn_orb
    );
    assert_eq!(
        d.num_eigenvalues.iter().copied().max(),
        Some(d.max_eigenvalues)
    );
    assert!(d.weights.iter().all(|w| w.is_finite()));
    assert_eq!(d.kpoint_indices.len(), d.num_kpoints);
}

#[test]
fn real_si2_file() {
    check_real_file(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../explorer/public/samples/Si2.pdos_bin"
    ));
}

#[test]
fn real_feo_file() {
    check_real_file(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../explorer/public/samples/FeO.pdos_bin"
    ));
}
