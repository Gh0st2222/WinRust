//! Signs the release manifests for the auto-updater (src/update) and the lists of checked mods (scripts/sign-mods.ps1).
//!   winrust-sign keygen <public key out>   new key pair; the private key goes to %USERPROFILE%\.winrust\update-signing.key
//!   winrust-sign sign <file> <signature out>
//!   winrust-sign verify <file> <signature> <public key>
//! There are two keys, and neither private key ever goes into the repository:
//! - The owner's update key (update-key.pub) signs releases and mods/verified.txt. Lose it and installed copies can no
//!   longer be updated automatically (they would need a new installer with a new public key): keep a backup offline.
//! - The moderators' key (mods-key.pub) signs only mods/checked.txt; WINRUST_SIGNING_KEY names its file. Lose it and you
//!   make a new one and sign that list again (mods/README.md); updates do not depend on it.
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use std::{env, fs, path::{Path, PathBuf}, process::exit};

fn key_path() -> PathBuf {
    env::var_os("WINRUST_SIGNING_KEY").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default()).join(r".winrust\update-signing.key"))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn fail(m: &str) -> ! {
    eprintln!("winrust-sign: {m}");
    exit(1)
}

/// Exactly N bytes in hex; spaces and line ends around them are fine.
fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let s = s.trim();
    (s.len() == N * 2 && s.bytes().all(|b| b.is_ascii_hexdigit())).then_some(())?;
    let b: Vec<u8> = (0..N * 2).step_by(2).filter_map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect();
    b.try_into().ok()
}

fn read_hex<const N: usize>(p: &Path) -> [u8; N] {
    let s = fs::read_to_string(p).unwrap_or_else(|e| fail(&format!("{}: {e}", p.display())));
    unhex(&s).unwrap_or_else(|| fail(&format!("{}: not {N} bytes in hex", p.display())))
}

fn is_signed(data: &[u8], sig: &[u8; 64], key: &[u8; 32]) -> bool {
    VerifyingKey::from_bytes(key).is_ok_and(|k| k.verify(data, &Signature::from_bytes(sig)).is_ok())
}

fn load() -> SigningKey {
    SigningKey::from_bytes(&read_hex(&key_path()))
}

fn main() {
    let a: Vec<String> = env::args().skip(1).collect();
    match a.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["keygen", out] => {
            let p = key_path();
            if p.exists() {
                fail(&format!("{} already exists: refusing to replace a key that installed copies trust", p.display()));
            }
            let mut seed = [0u8; 32];
            getrandom::getrandom(&mut seed).unwrap_or_else(|e| fail(&e.to_string()));
            let k = SigningKey::from_bytes(&seed);
            fs::create_dir_all(p.parent().unwrap()).unwrap_or_else(|e| fail(&e.to_string()));
            fs::write(&p, hex(&seed)).unwrap_or_else(|e| fail(&e.to_string()));
            fs::write(out, hex(k.verifying_key().as_bytes()) + "\n").unwrap_or_else(|e| fail(&e.to_string()));
            println!("private key: {} (back it up offline)\npublic key: {out}", p.display());
        }
        ["sign", file, out] => {
            let data = fs::read(file).unwrap_or_else(|e| fail(&format!("{file}: {e}")));
            fs::write(out, hex(&load().sign(&data).to_bytes()) + "\n").unwrap_or_else(|e| fail(&e.to_string()));
        }
        ["verify", file, sig, key] => {
            let data = fs::read(file).unwrap_or_else(|e| fail(&format!("{file}: {e}")));
            if !is_signed(&data, &read_hex(Path::new(sig)), &read_hex(Path::new(key))) {
                fail(&format!("{sig} is not a signature of {file} by {key}"));
            }
        }
        _ => fail("usage: winrust-sign keygen <public key out> | sign <file> <signature out> | verify <file> <signature> <public key>"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature() {
        let k = SigningKey::from_bytes(&[7; 32]);
        let key = k.verifying_key().to_bytes();
        let sig = k.sign(b"winrust-mods 1\n").to_bytes();
        assert!(is_signed(b"winrust-mods 1\n", &sig, &key));
        assert!(!is_signed(b"winrust-mods 2\n", &sig, &key), "changed data");
        assert!(!is_signed(b"winrust-mods 1\n", &sig, &SigningKey::from_bytes(&[8; 32]).verifying_key().to_bytes()), "another key");
        let mut bad = sig;
        bad[0] ^= 1;
        assert!(!is_signed(b"winrust-mods 1\n", &bad, &key), "changed signature");
    }

    #[test]
    fn hex_file() {
        assert_eq!(unhex(&(hex(&[0, 0x7f, 0xff]) + "\r\n")), Some([0, 0x7f, 0xff]));
        assert_eq!(unhex("AbCd"), Some([0xab, 0xcd]));
        for s in ["", "none", "abc", "ab", "abcdef", "abxy", "ab+1", "a\u{e9}b", "ab cd"] {
            assert_eq!(unhex::<2>(s), None, "{s:?}");
        }
    }
}
