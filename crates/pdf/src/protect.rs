//! Standard password protection (AES-256) and access checks.
use crate::doc::{err, Doc};
use ff_core::{FfError, Permissions, Result};
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{EncryptionState, EncryptionVersion, Permissions as P};
use std::{collections::BTreeMap, sync::Arc};

/// Whether the password carries owner rights in the original file.
pub fn is_owner(bytes: &[u8], password: &str) -> bool {
    // The structural parser strips encryption on load, so ask PDFium for the granted rights.
    crate::Pdfium::get()
        .ok()
        .and_then(|p| p.open(bytes.to_vec(), Some(password)).ok())
        .is_some_and(|v| v.owner())
}

pub fn protect(doc: &mut Doc, user: &str, owner: &str, allow: Permissions) -> Result<Vec<u8>> {
    if user.is_empty() && owner.is_empty() {
        return Err(FfError::invalid("enter a password"));
    }
    if user.len() > 127 || owner.len() > 127 {
        return Err(FfError::invalid("passwords can be at most 127 bytes"));
    }
    if user == owner && !(allow.print && allow.copy && allow.edit) {
        return Err(FfError::invalid(
            "use a different permissions password, or anyone who can open the file can lift the limits",
        ));
    }
    let mut perms = P::COPYABLE_FOR_ACCESSIBILITY;
    if allow.print {
        perms |= P::PRINTABLE | P::PRINTABLE_IN_HIGH_QUALITY;
    }
    if allow.copy {
        perms |= P::COPYABLE;
    }
    if allow.edit {
        perms |= P::MODIFIABLE | P::ANNOTABLE | P::FILLABLE | P::ASSEMBLABLE;
    }
    // An empty permissions password would grant everyone full rights; use an unguessable one.
    let random: String;
    let owner = if owner.is_empty() {
        random = (0..32).map(|_| format!("{:02x}", rand::random::<u8>())).collect();
        doc.warn("no-permissions-password", "the limits can be removed from a copy");
        &random
    } else {
        owner
    };
    let key: [u8; 32] = rand::random();
    doc.d.prune_objects();
    doc.d.trailer.remove(b"Prev");
    if !doc.d.trailer.has(b"ID") {
        let id = lopdf::Object::String(rand::random::<[u8; 16]>().to_vec(), lopdf::StringFormat::Hexadecimal);
        doc.d.trailer.set("ID", lopdf::Object::Array(vec![id.clone(), id]));
    }
    let f: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), f)]),
        file_encryption_key: &key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: owner,
        user_password: user,
        permissions: perms,
    })
    .map_err(err)?;
    doc.d.version = "2.0".into();
    doc.d.encryption_state = None;
    doc.d.encrypt(&state).map_err(err)?;
    let mut out = vec![];
    doc.d
        .save_to(&mut out)
        .map_err(|_| FfError::damaged("the document could not be written"))?;
    // Read back with the other engine: the right password opens it, a wrong one does not.
    let lib = crate::Pdfium::get()?;
    let n = doc.page_ids().len();
    let pages = lib
        .open(out.clone(), Some(if user.is_empty() { owner } else { user }))
        .map_err(|_| FfError::verify("the protected copy could not be opened"))?
        .pages;
    if pages != n {
        return Err(FfError::verify("the protected copy lost pages"));
    }
    if !user.is_empty() && lib.open(out.clone(), Some(&format!("{user}-{owner}-x"))).is_ok() {
        return Err(FfError::verify("the protected copy accepts a wrong password"));
    }
    Ok(out)
}
