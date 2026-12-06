use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyInit, KeyIvInit};
use aes::{Aes128, Aes192, Aes256};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use flate2::read::{ZlibDecoder, ZlibEncoder};
use flate2::Compression;
use md5::{Digest, Md5};
use rsa::pkcs8::DecodePublicKey;
use rsa::{Pkcs1v15Encrypt, RsaPublicKey};
use std::io::Read;

pub(super) fn native_buf_from(input: String, encoding: String) -> String {
    let bytes = match encoding.as_str() {
        "base64" => B64.decode(input.trim()).unwrap_or_default(),
        "hex" => hex::decode(input.trim()).unwrap_or_default(),
        "latin1" | "binary" => input.chars().map(|c| c as u8).collect(),
        _ => input.into_bytes(),
    };
    B64.encode(bytes)
}

pub(super) fn native_buf_to_string(b64: String, encoding: String) -> String {
    let bytes = B64.decode(b64.trim()).unwrap_or_default();
    match encoding.as_str() {
        "base64" => B64.encode(bytes),
        "hex" => hex::encode(bytes),
        "latin1" | "binary" => bytes.into_iter().map(|b| b as char).collect(),
        _ => String::from_utf8_lossy(&bytes).to_string(),
    }
}

pub(super) fn native_b64_encode_latin1(s: String) -> String {
    let bytes: Vec<u8> = s.chars().map(|c| (c as u32 & 0xff) as u8).collect();
    B64.encode(bytes)
}

pub(super) fn native_b64_decode_latin1(b64: String) -> String {
    let bytes = B64.decode(b64.trim()).unwrap_or_default();
    bytes.into_iter().map(|b| b as char).collect()
}

pub(super) fn native_md5(input: String) -> String {
    hex::encode(Md5::digest(input.as_bytes()))
}

pub(super) fn native_random_bytes(size: usize) -> String {
    let capped = size.min(4096);
    let mut buf = vec![0u8; capped];
    let _ = getrandom::getrandom(&mut buf);
    B64.encode(buf)
}

pub(super) fn native_aes_encrypt(
    data_b64: String,
    mode: String,
    key_b64: String,
    iv_b64: String,
) -> String {
    let data = B64.decode(data_b64.trim()).unwrap_or_default();
    let key = B64.decode(key_b64.trim()).unwrap_or_default();
    let iv = B64.decode(iv_b64.trim()).unwrap_or_default();

    let mode_lc = mode.to_ascii_lowercase();
    let encrypted = if mode_lc.contains("cbc") {
        let mut iv16 = [0u8; 16];
        let copy_len = iv.len().min(16);
        iv16[..copy_len].copy_from_slice(&iv[..copy_len]);
        match key.len() {
            16 => cbc::Encryptor::<Aes128>::new_from_slices(&key, &iv16)
                .map(|enc| enc.encrypt_padded_vec_mut::<Pkcs7>(&data))
                .unwrap_or_default(),
            24 => cbc::Encryptor::<Aes192>::new_from_slices(&key, &iv16)
                .map(|enc| enc.encrypt_padded_vec_mut::<Pkcs7>(&data))
                .unwrap_or_default(),
            32 => cbc::Encryptor::<Aes256>::new_from_slices(&key, &iv16)
                .map(|enc| enc.encrypt_padded_vec_mut::<Pkcs7>(&data))
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    } else {
        match key.len() {
            16 => ecb::Encryptor::<Aes128>::new_from_slice(&key)
                .map(|enc| enc.encrypt_padded_vec_mut::<Pkcs7>(&data))
                .unwrap_or_default(),
            24 => ecb::Encryptor::<Aes192>::new_from_slice(&key)
                .map(|enc| enc.encrypt_padded_vec_mut::<Pkcs7>(&data))
                .unwrap_or_default(),
            32 => ecb::Encryptor::<Aes256>::new_from_slice(&key)
                .map(|enc| enc.encrypt_padded_vec_mut::<Pkcs7>(&data))
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    };

    B64.encode(encrypted)
}

pub(super) fn native_rsa_encrypt(data_b64: String, pem: String) -> String {
    let data = B64.decode(data_b64.trim()).unwrap_or_default();
    let Ok(pub_key) = RsaPublicKey::from_public_key_pem(&pem) else {
        return String::new();
    };
    let mut rng = rand::thread_rng();
    let encrypted = pub_key
        .encrypt(&mut rng, Pkcs1v15Encrypt, &data)
        .unwrap_or_default();
    B64.encode(encrypted)
}

pub(super) fn native_zlib_inflate(b64: String) -> String {
    let bytes = B64.decode(b64.trim()).unwrap_or_default();
    let mut decoder = ZlibDecoder::new(&bytes[..]);
    let mut out = Vec::new();
    let _ = decoder.read_to_end(&mut out);
    B64.encode(out)
}

pub(super) fn native_zlib_deflate(b64: String) -> String {
    let bytes = B64.decode(b64.trim()).unwrap_or_default();
    let mut encoder = ZlibEncoder::new(&bytes[..], Compression::default());
    let mut out = Vec::new();
    let _ = encoder.read_to_end(&mut out);
    B64.encode(out)
}
