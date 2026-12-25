//! OCSP responses are checked offline: their signature, responder and time window decide what they prove.
use der::Encode;
use ff_core::Revocation;
use ff_pdf::{
    sign::{self, Identity, Note},
    trust, Doc,
};
use lopdf::{Dictionary, Object};
use std::{
    path::Path,
    process::Command,
    time::{Duration, SystemTime},
};

fn run(dir: &Path, program: &str, args: &[&str]) -> String {
    let o = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("{program}: {e}"));
    let t = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{program} {args:?}: {t}");
    t
}

fn authority(dir: &Path) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    std::fs::write(
        dir.join("x.cnf"),
        "[req]\ndistinguished_name=dn\n[dn]\n[v3_ca]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n\
         [v3_user]\nbasicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature\n\
         [v3_responder]\nbasicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=OCSPSigning\n",
    )
    .unwrap();
    let new = |file: &str, subject: &str| {
        run(
            dir,
            "openssl",
            &[
                "req",
                "-config",
                "x.cnf",
                "-new",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-keyout",
                &format!("{file}.key"),
                "-out",
                &format!("{file}.csr"),
                "-subj",
                subject,
            ],
        );
    };
    new("root", "/CN=Synthetic Root");
    run(
        dir,
        "openssl",
        &[
            "x509",
            "-req",
            "-in",
            "root.csr",
            "-signkey",
            "root.key",
            "-days",
            "30",
            "-extfile",
            "x.cnf",
            "-extensions",
            "v3_ca",
            "-out",
            "root.pem",
        ],
    );
    for (file, subject, ext) in [
        ("user", "/CN=Ada Example", "v3_user"),
        ("responder", "/CN=Synthetic Responder", "v3_responder"),
    ] {
        new(file, subject);
        run(
            dir,
            "openssl",
            &[
                "x509",
                "-req",
                "-in",
                &format!("{file}.csr"),
                "-CA",
                "root.pem",
                "-CAkey",
                "root.key",
                "-CAcreateserial",
                "-days",
                "20",
                "-extfile",
                "x.cnf",
                "-extensions",
                ext,
                "-out",
                &format!("{file}.pem"),
            ],
        );
    }
    let serial_text = run(dir, "openssl", &["x509", "-in", "user.pem", "-noout", "-serial"]);
    let serial = serial_text.trim().strip_prefix("serial=").unwrap().to_owned();
    // V status, expiry far away, no revocation date, serial, name, subject.
    let entry = |status: &str, revoked: &str| {
        format!("{status}\t991231235959Z\t{revoked}\t{serial}\tunknown\t/CN=Ada Example\n")
    };
    std::fs::write(dir.join("index.txt"), entry("V", "")).unwrap();
    std::fs::write(dir.join("revoked.txt"), entry("R", "240101000000Z")).unwrap();
    std::fs::write(dir.join("other.txt"), entry("V", "").replace(&serial, "01")).unwrap();
    run(
        dir,
        "openssl",
        &[
            "ocsp",
            "-issuer",
            "root.pem",
            "-cert",
            "user.pem",
            "-no_nonce",
            "-reqout",
            "req.der",
        ],
    );
    run(
        dir,
        "openssl",
        &[
            "pkcs12",
            "-export",
            "-inkey",
            "user.key",
            "-in",
            "user.pem",
            "-out",
            "user.p12",
            "-passout",
            "pass:synthetic",
        ],
    );
    (
        std::fs::read(dir.join("user.p12")).unwrap(),
        std::fs::read(dir.join("root.pem")).unwrap(),
        std::fs::read(dir.join("user.pem")).unwrap(),
    )
}

fn response(dir: &Path, index: &str, out: &str, delegated: bool, no_certs: bool) {
    let signer = if delegated { "responder" } else { "root" };
    let (cert, key) = (format!("{signer}.pem"), format!("{signer}.key"));
    let mut args = vec![
        "ocsp", "-index", index, "-rsigner", &cert, "-rkey", &key, "-CA", "root.pem", "-reqin", "req.der", "-respout",
        out, "-ndays", "1",
    ];
    if no_certs {
        args.push("-resp_no_certs");
    }
    run(dir, "openssl", &args);
}

fn sample() -> Doc {
    let mut d = Doc::blank();
    let ids: Vec<_> = (0..1)
        .map(|_| ff_pdf::pages::blank_page(&mut d, 400.0, 600.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    d
}
fn note() -> Note<'static> {
    Note {
        reason: "",
        location: "",
        place: None,
        when: SystemTime::now() + Duration::from_secs(120),
    }
}

#[test]
fn ocsp_responses_need_a_valid_signature_and_time() {
    let t = tempfile::tempdir().unwrap();
    let (p12, root_pem, _user_pem) = authority(t.path());
    let root = trust::read(&root_pem).unwrap();
    let user = trust::read(&std::fs::read(t.path().join("user.pem")).unwrap()).unwrap();
    let who = Identity::open(&p12, "synthetic").unwrap();
    // Signed with the user certificate, whose issuer is the root.
    let signed = sign::sign(&sample().save().unwrap(), &who, &note()).unwrap();
    let _ = &signed;

    // Capture the verification time after every responder has issued its reply.
    response(t.path(), "index.txt", "good.der", false, true);
    response(t.path(), "index.txt", "delegated.der", true, false);
    response(t.path(), "revoked.txt", "revoked.der", false, false);
    response(t.path(), "other.txt", "other.der", false, false);
    let good = std::fs::read(t.path().join("good.der")).unwrap();
    let now = SystemTime::now();
    assert_eq!(
        trust::ocsp(&user[0], &root[0], &root, std::slice::from_ref(&good), now),
        Revocation::NotListed
    );
    // A response is outdated once its validity period has passed.
    assert_eq!(
        trust::ocsp(
            &user[0],
            &root[0],
            &root,
            std::slice::from_ref(&good),
            now + Duration::from_secs(3 * 86400)
        ),
        Revocation::Outdated
    );
    // Another certificate is not covered by this response.
    let other = trust::read(&std::fs::read(t.path().join("responder.pem")).unwrap()).unwrap();
    assert_eq!(
        trust::ocsp(&other[0], &root[0], &root, std::slice::from_ref(&good), now),
        Revocation::Unknown
    );
    // A changed byte in the signature makes the response unusable, so the answer stays unknown.
    let mut bad = good.clone();
    let last = bad.len() - 1;
    bad[last] ^= 1;
    assert_eq!(trust::ocsp(&user[0], &root[0], &root, &[bad], now), Revocation::Unknown);
    // A responder allowed by the issuer can answer too.
    let delegated = std::fs::read(t.path().join("delegated.der")).unwrap();
    assert_eq!(
        trust::ocsp(&user[0], &root[0], &root, &[delegated], now),
        Revocation::NotListed
    );
    // Revoked before the signing moment.
    let revoked = std::fs::read(t.path().join("revoked.der")).unwrap();
    assert_eq!(
        trust::ocsp(&user[0], &root[0], &root, std::slice::from_ref(&revoked), now),
        Revocation::Revoked
    );
    assert_eq!(
        trust::ocsp(
            &user[0],
            &root[0],
            &root,
            &[revoked],
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000)
        ),
        Revocation::Outdated
    );
    // A response for another serial says nothing about this one.
    let other = std::fs::read(t.path().join("other.der")).unwrap();
    assert_eq!(
        trust::ocsp(&user[0], &root[0], &root, &[other], now),
        Revocation::Unknown
    );
}

/// Adds an object behind a file without touching what is there, as another program would.
fn later(b: &[u8], change: impl FnOnce(&mut lopdf::Document)) -> Vec<u8> {
    let old = lopdf::Document::load_mem(b).unwrap();
    let mut new = old.clone();
    change(&mut new);
    let from = b.windows(9).rposition(|w| w == b"startxref").unwrap();
    let from: usize = String::from_utf8_lossy(&b[from + 9..])
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let (mut out, mut table) = (b.to_vec(), String::from("xref\n"));
    if out.last() != Some(&b'\n') {
        out.push(b'\n');
    }
    for (id, o) in &new.objects {
        if old.objects.get(id) == Some(o) {
            continue;
        }
        table += &format!("{} 1\n{:010} {:05} n \n", id.0, out.len(), id.1);
        let mut one = lopdf::Document::with_version("1.7");
        one.objects.insert(*id, o.clone());
        let mut w = vec![];
        one.save_to(&mut w).unwrap();
        let start = w.windows(4).position(|x| x == b" obj").unwrap();
        let start = w[..start].iter().rposition(|c| *c == b'\n').unwrap() + 1;
        let end = w.windows(6).position(|x| x == b"endobj").unwrap() + 6;
        out.extend(&w[start..end]);
        out.push(b'\n');
    }
    let root = old.trailer.get(b"Root").unwrap().as_reference().unwrap();
    let at = out.len();
    out.extend(
        format!(
            "{table}trailer\n<< /Size {} /Root {} {} R /Prev {from} >>\nstartxref\n{at}\n%%EOF\n",
            new.max_id + 1,
            root.0,
            root.1
        )
        .bytes(),
    );
    out
}

#[test]
fn embedded_and_supplied_ocsp_evidence_is_used_offline() {
    let t = tempfile::tempdir().unwrap();
    let (p12, root_pem, _) = authority(t.path());
    let root = trust::read(&root_pem).unwrap();
    let who = Identity::open(&p12, "synthetic").unwrap();
    response(t.path(), "index.txt", "good.der", false, true);
    let der = std::fs::read(t.path().join("good.der")).unwrap();
    let signed = sign::sign(&sample().save().unwrap(), &who, &note()).unwrap();

    // Without evidence in the file or supplied, revocation stays unknown.
    let plain = &sign::verify_with(&signed, &root)[0];
    assert_eq!(
        (plain.integrity, plain.trust, plain.revoked),
        (
            ff_core::Integrity::Intact,
            ff_core::ChainTrust::Trusted,
            Revocation::Unknown
        )
    );

    // A supplied response is checked and answers for the signing time.
    let supplied = &sign::verify_with_ocsp(&signed, &root, std::slice::from_ref(&der))[0];
    assert_eq!(supplied.revoked, Revocation::NotListed);

    // The same response stored in the document's DSS works too.
    let root_der = {
        let c = trust::read(&root_pem).unwrap();
        c[0].to_der().unwrap()
    };
    let with = later(&signed, |d| {
        let ocsp = d.add_object(lopdf::Stream::new(Dictionary::new(), der));
        let cert = d.add_object(lopdf::Stream::new(Dictionary::new(), root_der));
        let root_id = d.trailer.get(b"Root").unwrap().as_reference().unwrap();
        d.get_dictionary_mut(root_id).unwrap().set(
            "DSS",
            Dictionary::from_iter([
                ("OCSPs", Object::Array(vec![ocsp.into()])),
                ("Certs", Object::Array(vec![cert.into()])),
            ]),
        );
    });
    let embedded = &sign::verify_with(&with, &root)[0];
    assert_eq!(
        (embedded.integrity, embedded.trust, embedded.revoked),
        (
            ff_core::Integrity::Intact,
            ff_core::ChainTrust::Trusted,
            Revocation::NotListed
        )
    );
    assert!(embedded
        .additions
        .as_deref()
        .unwrap()
        .contains(&ff_core::Addition::Evidence));
}
