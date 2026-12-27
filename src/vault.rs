//! Coffre des mots de passe : un fichier chiffré (XChaCha20-Poly1305) dont la clé est confiée au système,
//! Trousseau sous macOS, DPAPI sous Windows. Rien n'est jamais écrit en clair.

use crate::{
    nav,
    store::{data_dir, now, write_bytes},
};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce, aead::Aead};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Login {
    pub id: u32,
    /// Origine : `https://exemple.fr`.
    pub site: String,
    pub user: String,
    pub password: String,
    pub added: u64,
}

pub struct Vault {
    key: [u8; 32],
    pub logins: Vec<Login>,
}

/// Où la clé est gardée, pour l'annoncer sans mentir.
pub const KEEPER: &str = if cfg!(target_os = "macos") {
    "le Trousseau de macOS"
} else if cfg!(target_os = "windows") {
    "votre session Windows (DPAPI)"
} else {
    "un fichier lisible par votre seul compte"
};

fn file() -> PathBuf {
    data_dir().join("coffre.bin")
}

fn seal(key: &[u8; 32], logins: &[Login]) -> Result<Vec<u8>, String> {
    let mut nonce = [0; 24];
    getrandom::fill(&mut nonce).map_err(|e| format!("Générateur aléatoire indisponible : {e}"))?;
    let clear = serde_json::to_vec(logins).map_err(|e| e.to_string())?;
    let sealed = XChaCha20Poly1305::new(&(*key).into()).encrypt(&XNonce::from(nonce), clear.as_slice());
    Ok([nonce.to_vec(), sealed.map_err(|_| "Chiffrement impossible.")?].concat())
}

fn unseal(key: &[u8; 32], data: &[u8]) -> Result<Vec<Login>, String> {
    let (nonce, sealed) = data.split_first_chunk::<24>().ok_or("Coffre illisible.")?;
    let clear = XChaCha20Poly1305::new(&(*key).into())
        .decrypt(&XNonce::from(*nonce), sealed)
        .map_err(|_| "Coffre illisible : il a été modifié, ou vient d’un autre ordinateur.")?;
    serde_json::from_slice(&clear).map_err(|_| "Coffre illisible.".into())
}

impl Vault {
    /// Sans rien demander au système : l'ouvrir peut afficher une question du Trousseau.
    pub fn exists() -> bool {
        file().exists()
    }

    /// Ouvre le coffre, ou en crée un. Une clé perdue n'écrase jamais un coffre existant.
    pub fn open() -> Result<Self, String> {
        let data = fs::read(file()).ok();
        let key = match (system::load()?, &data) {
            (Some(key), _) => key,
            (None, Some(_)) => {
                return Err("La clé du coffre n’est plus dans le système : il ne peut pas être ouvert.".into());
            }
            (None, None) => {
                let mut key = [0; 32];
                getrandom::fill(&mut key).map_err(|e| format!("Générateur aléatoire indisponible : {e}"))?;
                system::keep(&key)?;
                key
            }
        };
        let logins = data.map_or(Ok(Vec::new()), |data| unseal(&key, &data))?;
        Ok(Self { key, logins })
    }

    pub fn save(&self) -> Result<(), String> {
        write_bytes(&file(), &seal(&self.key, &self.logins)?).map_err(|e| format!("Coffre non enregistré : {e}"))
    }

    /// Ajoute ou met à jour. Rend vrai s'il s'agit d'un compte nouveau.
    pub fn add(&mut self, login: Login) -> bool {
        if let Some(old) = self.logins.iter_mut().find(|l| l.site == login.site && l.user == login.user) {
            old.password = login.password;
            return false;
        }
        let id = self.logins.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        self.logins.push(Login { id, added: now(), ..login });
        self.logins.sort_by(|a, b| nav::host(&a.site).cmp(nav::host(&b.site)).then(a.user.cmp(&b.user)));
        true
    }

    /// Comptes d'une page, et d'elle seule : même hôte, et jamais d'un site chiffré vers un site qui ne l'est pas.
    pub fn matching(&self, url: &str) -> Vec<&Login> {
        let Some(page) = origin(url) else { return Vec::new() };
        self.logins
            .iter()
            .filter(|l| bare(&l.site) == bare(&page) && (page.starts_with("https://") || l.site.starts_with("http://")))
            .collect()
    }
}

fn bare(origin: &str) -> &str {
    let host = origin.split_once("://").map_or(origin, |p| p.1);
    host.strip_prefix("www.").unwrap_or(host)
}

/// Origine d'une adresse web, sans identifiants : `https://a:b@Exemple.fr/x` donne `https://exemple.fr`.
pub fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    // L'antislash vaut une barre pour les navigateurs : `https://banque.fr\@piege.fr` va à banque.fr.
    let host = rest.split(['/', '?', '#', '\\']).next()?.rsplit('@').next()?.to_ascii_lowercase();
    let host = host.strip_suffix(if scheme == "https" { ":443" } else { ":80" }).unwrap_or(&host);
    (["https", "http"].contains(&scheme.as_str()) && !host.is_empty()).then(|| format!("{scheme}://{host}"))
}

/// Export CSV de Chrome, Edge, Brave, Firefox ou Safari, reconnu à ses en-têtes. Rend aussi le nombre de
/// lignes sans adresse web (applications Android, notes) ou sans mot de passe.
pub fn parse_csv(text: &str) -> Option<(Vec<Login>, usize)> {
    let mut rows = csv(text.trim_start_matches('\u{feff}')).into_iter();
    let head: Vec<String> = rows.next()?.iter().map(|h| h.trim().to_lowercase()).collect();
    let column = |names: &[&str]| head.iter().position(|h| names.contains(&h.as_str()));
    let (url, user, password) = (column(&["url"])?, column(&["username"])?, column(&["password"])?);
    let mut skipped = 0;
    let logins = rows.filter(|r| r.iter().any(|c| !c.is_empty())).filter_map(|row| {
        let cell = |n: usize| row.get(n).cloned().unwrap_or_default();
        match origin(&cell(url)) {
            Some(site) if !cell(password).is_empty() => {
                Some(Login { site, user: cell(user), password: cell(password), ..Login::default() })
            }
            _ => {
                skipped += 1;
                None
            }
        }
    });
    let logins = logins.collect();
    Some((logins, skipped))
}

fn csv(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => cell.extend(chars.next()),
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// Script de remplissage, lancé dans la page sur demande de l'utilisateur seulement.
pub fn fill_script(login: &Login) -> String {
    let values = serde_json::to_string(&[&login.user, &login.password]).expect("texte");
    format!("({})(...{values})", include_str!("../assets/remplir.js").trim())
}

#[cfg(target_os = "macos")]
mod system {
    //! Trousseau, par l'API « generic password » : présente de macOS 10.2 à aujourd'hui.
    use std::ffi::c_void;

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecKeychainFindGenericPassword(
            keychain: *const c_void,
            service_len: u32,
            service: *const u8,
            account_len: u32,
            account: *const u8,
            password_len: *mut u32,
            password: *mut *mut c_void,
            item: *mut *mut c_void,
        ) -> i32;
        fn SecKeychainAddGenericPassword(
            keychain: *const c_void,
            service_len: u32,
            service: *const u8,
            account_len: u32,
            account: *const u8,
            password_len: u32,
            password: *const c_void,
            item: *mut *mut c_void,
        ) -> i32;
        fn SecKeychainItemFreeContent(attributes: *mut c_void, data: *mut c_void) -> i32;
    }

    const SERVICE: &str = "Ferrox";
    /// Une clé par profil. Celle du principal garde le nom qu'elle a toujours eu.
    fn account() -> String {
        match crate::profiles::current() {
            0 => "Coffre des mots de passe".into(),
            id => format!("Coffre des mots de passe, profil {id}"),
        }
    }

    const NOT_FOUND: i32 = -25_300;

    pub fn load() -> Result<Option<[u8; 32]>, String> {
        let account = account();
        let (mut len, mut data) = (0u32, std::ptr::null_mut());
        // Les longueurs décrivent des chaînes valides ; le système alloue `data`, rendu juste après.
        let status = unsafe {
            SecKeychainFindGenericPassword(
                std::ptr::null(),
                SERVICE.len() as u32,
                SERVICE.as_ptr(),
                account.len() as u32,
                account.as_ptr(),
                &mut len,
                &mut data,
                std::ptr::null_mut(),
            )
        };
        match status {
            0 => {
                let key = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), len as usize) }.try_into();
                unsafe { SecKeychainItemFreeContent(std::ptr::null_mut(), data) };
                key.map(Some).map_err(|_| "Clé du Trousseau invalide.".into())
            }
            NOT_FOUND => Ok(None),
            code => Err(format!("Le Trousseau a refusé l’accès (code {code}).")),
        }
    }

    pub fn keep(key: &[u8; 32]) -> Result<(), String> {
        let account = account();
        let status = unsafe {
            SecKeychainAddGenericPassword(
                std::ptr::null(),
                SERVICE.len() as u32,
                SERVICE.as_ptr(),
                account.len() as u32,
                account.as_ptr(),
                32,
                key.as_ptr().cast(),
                std::ptr::null_mut(),
            )
        };
        if status == 0 { Ok(()) } else { Err(format!("Le Trousseau a refusé la clé (code {status}).")) }
    }
}

#[cfg(target_os = "windows")]
mod system {
    //! DPAPI : la clé est chiffrée pour cette session Windows, seule capable de la relire.
    use crate::store::{data_dir, write_bytes};
    use std::ffi::c_void;

    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }

    type Transform = unsafe extern "system" fn(
        *const Blob,
        *const c_void,
        *const Blob,
        *const c_void,
        *const c_void,
        u32,
        *mut Blob,
    ) -> i32;

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            input: *const Blob,
            name: *const c_void,
            entropy: *const Blob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *const Blob,
            name: *const c_void,
            entropy: *const Blob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    fn run(transform: Transform, data: &[u8]) -> Result<Vec<u8>, String> {
        const NO_WINDOW: u32 = 1;
        let input = Blob { len: data.len() as u32, data: data.as_ptr().cast_mut() };
        let mut output = Blob { len: 0, data: std::ptr::null_mut() };
        let none = std::ptr::null::<c_void>();
        // `input` n'est que lu ; Windows alloue `output`, rendu juste après.
        if unsafe { transform(&input, none, std::ptr::null(), none, none, NO_WINDOW, &mut output) } == 0 {
            return Err("Windows a refusé d’ouvrir la clé du coffre.".into());
        }
        let result = unsafe { std::slice::from_raw_parts(output.data, output.len as usize) }.to_vec();
        unsafe { LocalFree(output.data.cast()) };
        Ok(result)
    }

    pub fn load() -> Result<Option<[u8; 32]>, String> {
        let Ok(sealed) = std::fs::read(data_dir().join("coffre.cle")) else { return Ok(None) };
        run(CryptUnprotectData, &sealed)?.try_into().map(Some).map_err(|_| "Clé du coffre invalide.".into())
    }

    pub fn keep(key: &[u8; 32]) -> Result<(), String> {
        let sealed = run(CryptProtectData, key)?;
        write_bytes(&data_dir().join("coffre.cle"), &sealed).map_err(|e| format!("Clé non enregistrée : {e}"))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod system {
    //! shortcut: Linux ne sert qu'au développement, la clé y est un simple fichier 0600. Passer par
    //! Secret Service si une version Linux est distribuée.
    use crate::store::data_dir;
    use std::{fs, io::Write, os::unix::fs::OpenOptionsExt};

    pub fn load() -> Result<Option<[u8; 32]>, String> {
        let Ok(key) = fs::read(data_dir().join("coffre.cle")) else { return Ok(None) };
        key.try_into().map(Some).map_err(|_| "Clé du coffre invalide.".into())
    }

    pub fn keep(key: &[u8; 32]) -> Result<(), String> {
        fs::create_dir_all(data_dir())
            .and_then(|()| {
                fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(data_dir().join("coffre.cle"))
            })
            .and_then(|mut file| file.write_all(key))
            .map_err(|e| format!("Clé non enregistrée : {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault() -> Vault {
        let mut vault = Vault { key: [7; 32], logins: Vec::new() };
        for (site, user) in [("https://banque.fr", "a"), ("http://vieux.fr", "b"), ("https://www.site.fr", "c")] {
            assert!(vault.add(Login {
                site: site.into(),
                user: user.into(),
                password: "Sécret".into(),
                ..Login::default()
            }));
        }
        vault
    }

    #[test]
    fn the_file_never_holds_clear_text_and_resists_tampering() {
        let vault = vault();
        let mut data = seal(&vault.key, &vault.logins).unwrap();
        let has = |needle: &str| data.windows(needle.len()).any(|w| w == needle.as_bytes());
        assert!(!has("Sécret") && !has("banque"));
        assert_eq!(unseal(&vault.key, &data).unwrap(), vault.logins);
        assert!(unseal(&[8; 32], &data).is_err() && unseal(&vault.key, &data[..10]).is_err());
        *data.last_mut().unwrap() ^= 1;
        assert!(unseal(&vault.key, &data).is_err());
    }

    #[test]
    fn logins_only_go_to_their_own_site() {
        let vault = vault();
        let users = |url: &str| vault.matching(url).iter().map(|l| l.user.clone()).collect::<String>();
        assert_eq!(users("https://banque.fr/connexion"), "a");
        assert_eq!((users("https://site.fr/"), users("https://vieux.fr/")), ("c".into(), "b".into()));
        for trap in [
            "http://banque.fr/",
            "https://banque.fr.piege.fr/",
            "https://piege.fr/https://banque.fr",
            "https://banque.fr@piege.fr/",
            "https://banque.fr:8443/",
            "https://xbanque.fr",
            "file:///banque.fr",
        ] {
            assert_eq!(users(trap), "", "{trap}");
        }
    }

    #[test]
    fn csv_exports_are_read() {
        let chrome = "name,url,username,password,note\r\nBanque,https://banque.fr/x,moi,\"a,\"\"b\"\"\nc\",\r\nApp,android://k@app,moi,x,\n";
        let (logins, skipped) = parse_csv(chrome).unwrap();
        assert_eq!((logins.len(), skipped), (1, 1));
        assert_eq!((logins[0].site.as_str(), logins[0].password.as_str()), ("https://banque.fr", "a,\"b\"\nc"));
        assert_eq!(parse_csv("\u{feff}Title,URL,Username,Password\nx,https://a.fr,u,p").unwrap().0.len(), 1);
        assert!(parse_csv("a,b\n1,2").is_none());
    }

    #[test]
    fn values_cannot_escape_the_fill_script() {
        let login = Login { user: "\");alert(1)//".into(), password: "\\".into(), ..Login::default() };
        assert!(fill_script(&login).ends_with(r#"(...["\");alert(1)//","\\"])"#));
    }
}
