use rustyshare::tools::{decode_qr_from_image, generate_qr_image};

#[test]
fn qr_encode_and_decode_roundtrip_exact_payload() {
    let payload = "https://github.com/fmoghaddampoor/RustyShare";
    let qr_img = generate_qr_image(payload, 6).expect("generate QR image");
    assert!(qr_img.width() >= 100);
    let decoded = decode_qr_from_image(&qr_img).expect("decode generated QR");
    assert_eq!(decoded, vec![payload.to_string()]);
}