use super::*;
fn pdf(mark: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut refs = String::from("0000000000 65535 f \n");
    for (i, body) in [
        "<< /Type /Catalog /Pages 2 0 R /Metadata 5 0 R >>",
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] /Contents 6 0 R >>",
        &format!("<< /Producer ({mark}) >>"),
        &format!("<< /Type /Metadata /Subtype /XML /Length {} >>\nstream\n{mark}\nendstream", mark.len()),
        &format!("<< /Length {} >>\nstream\n%{mark}\nendstream", mark.len() + 1),
    ]
    .iter()
    .enumerate()
    {
        refs += &format!("{:010} 00000 n \n", out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    out.extend(format!("xref\n0 7\n{refs}trailer\n<< /Root 1 0 R /Info 4 0 R /Size 7 >>\nstartxref\n{}\n%%EOF\n", out.len()).as_bytes());
    out
}
#[test]
fn metadata_and_encryption_follow_the_export_policy() {
    let clear = rewrite(pdf("New"), None).unwrap();
    let c = Document::open(clear.into()).unwrap();
    assert!(!c.trailer().contains(b"Info"));
    assert!(!c.get(c.root().unwrap()).as_dict().unwrap().contains(b"Metadata"));

    for alg in [None, Some(cos::Algorithm::Aes128), Some(cos::Algorithm::Aes256)] {
        let mut s = Document::open(pdf("Original").into()).unwrap();
        if let Some(algorithm) = alg {
            s.set_encryption(&cos::NewEncryption {
                algorithm,
                user_password: "sample",
                owner_password: "sample-owner",
                permissions: -4,
                encrypt_metadata: true,
                seed: [31; 32],
            })
            .unwrap();
            s = Document::open_with_password(cos::write_full(&s, &Default::default()).unwrap().into(), Some("sample")).unwrap();
        }
        let out = rewrite(pdf("New"), Some(s)).unwrap();
        if alg.is_some() {
            assert!(Document::open(out.clone().into()).is_err());
        }
        let t = Document::open_with_password(out.into(), Some("sample")).unwrap();
        let info = t.resolve(t.trailer().get(b"Info").unwrap());
        assert!(matches!(info.as_dict().unwrap().get(b"Producer"),Some(Object::String(s)) if s.bytes==b"Original"), "{info:?}");
        let mut streams = vec![];
        for (_, o) in t.scan_objects() {
            if let Object::Stream(st) = &*o {
                streams.push(st.raw.to_vec());
            }
        }
        assert!(
            streams.contains(&b"Original".to_vec()) && streams.contains(&b"%New".to_vec()) && !streams.contains(&b"%Original".to_vec()),
            "{streams:?}"
        );
    }
}
