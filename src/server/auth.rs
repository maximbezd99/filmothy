//! Signing in, for those who want it: a username and passcode, and the tokens given to whoever knows them.
//!
//! What a token says is in it, signed with a secret that's made anew with each passcode: changing that signs
//! everyone out. Only what must work once is kept: which refresh token of an assistant is the last one.

use crate::config::{Config, write_private};
use crate::error::{Error, Result};
use argon2::{Argon2, password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash}};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::Sha256;
use std::{collections::BTreeMap, fs, io, path::{Path, PathBuf}, sync::Mutex, time::{SystemTime, UNIX_EPOCH}};

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;
/// Without the app being opened, or the assistant used.
pub const SESSION_LASTS: u64 = 90 * DAY;
pub const ACCESS_LASTS: u64 = HOUR;
/// An answer can get lost on its way: the refresh token before the last one still works for so long.
const LOST_ANSWER: u64 = 60;
const MIN_PASSCODE: usize = 8;

#[derive(Serialize, Deserialize)]
struct Account {
    username: String,
    /// Argon2id, with its salt.
    passcode: String,
    secret: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Token {
    /// A browser that's signed in.
    Session { until: u64 },
    /// For scripts and assistants on this computer.
    Key { made: u64 },
    /// An assistant's, for the MCP server only.
    Access { until: u64 },
    Refresh { grant: String, turn: u64, client: String },
    /// An assistant that has registered: its id says all there is to know about it.
    Client { name: String, back: Vec<String> },
}

/// What an assistant was allowed.
#[derive(Serialize, Deserialize, Clone)]
struct Grant {
    /// Which of its refresh tokens is the last one.
    turn: u64,
    at: u64,
}

pub struct Auth {
    account: Account,
    grants_file: PathBuf,
    grants: Mutex<BTreeMap<String, Grant>>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn random() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("the system has no random numbers");
    URL_SAFE_NO_PAD.encode(b)
}

fn files() -> Result<(PathBuf, PathBuf)> {
    let config = Config::file().ok_or_else(|| Error::internal("there's no folder for settings"))?;
    Ok((config.with_file_name("auth.json"), config.with_file_name("auth-assistants.json")))
}

fn read<T: DeserializeOwned>(file: &Path) -> Result<Option<T>> {
    match fs::read(file) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes).map_err(|e| Error::invalid(format!("{} is damaged: {e}", file.display())))?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::internal(format!("can't read {}: {e}", file.display()))),
    }
}

fn remove(file: &Path) -> Result<bool> {
    match fs::remove_file(file) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

impl Auth {
    /// `None`: nobody needs to sign in. An error isn't that: the app mustn't start open because a file can't be read.
    pub fn load() -> Result<Option<Auth>> {
        let (file, grants_file) = files()?;
        let Some(account) = read::<Account>(&file)? else { return Ok(None) };
        let grants = Mutex::new(read(&grants_file)?.unwrap_or_default());
        Ok(Some(Auth { account, grants_file, grants }))
    }

    /// Everyone who was signed in no longer is.
    pub fn set(username: &str, passcode: &str) -> Result<()> {
        let username = username.trim();
        if username.is_empty() {
            return Err(Error::invalid("the username is empty"));
        }
        if passcode.chars().count() < MIN_PASSCODE {
            return Err(Error::invalid(format!("the passcode needs at least {MIN_PASSCODE} characters")));
        }
        let hash = Argon2::default().hash_password(passcode.as_bytes()).map_err(|e| Error::internal(e.to_string()))?;
        let account = Account { username: username.into(), passcode: hash.to_string(), secret: random() };
        let (file, grants_file) = files()?;
        write_private(&file, &serde_json::to_string_pretty(&account)?)?;
        remove(&grants_file)?;
        Ok(())
    }

    /// -> whether it was on
    pub fn turn_off() -> Result<bool> {
        let (file, grants_file) = files()?;
        remove(&grants_file)?;
        Ok(remove(&file)?)
    }

    pub fn username(&self) -> &str {
        &self.account.username
    }

    /// Slow, on purpose: not for the threads that answer requests.
    pub fn knows(&self, username: &str, passcode: &str) -> bool {
        // The passcode is looked at either way, so how long it takes doesn't tell whether the username is right.
        let right = PasswordHash::new(&self.account.passcode).is_ok_and(|h| Argon2::default().verify_password(passcode.as_bytes(), &h).is_ok());
        // Phones start a field with a capital letter.
        right && username.trim().to_lowercase() == self.account.username.to_lowercase()
    }

    fn signature(&self, said: &str) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(self.account.secret.as_bytes()).expect("any length will do");
        mac.update(said.as_bytes());
        mac
    }

    pub fn sign(&self, token: &Token) -> String {
        let said = URL_SAFE_NO_PAD.encode(serde_json::to_vec(token).expect("it's plain data"));
        let signature = URL_SAFE_NO_PAD.encode(self.signature(&said).finalize().into_bytes());
        format!("{said}.{signature}")
    }

    /// What it says, if it's one of ours and still holds.
    pub fn read(&self, token: &str) -> Option<Token> {
        let (said, signature) = token.split_once('.')?;
        self.signature(said).verify_slice(&URL_SAFE_NO_PAD.decode(signature).ok()?).ok()?;
        let token = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(said).ok()?).ok()?;
        match token {
            Token::Session { until } | Token::Access { until } if until <= now() => None,
            token => Some(token),
        }
    }

    pub fn session(&self) -> String {
        self.sign(&Token::Session { until: now() + SESSION_LASTS })
    }

    pub fn key(&self) -> String {
        self.sign(&Token::Key { made: now() })
    }

    /// An access token, and the refresh token that gets the next one.
    pub fn allow(&self, client: &str) -> Result<(String, String)> {
        let grant = random();
        let mut grants = self.grants.lock().unwrap();
        grants.retain(|_, g| g.at + SESSION_LASTS > now());
        self.next(&mut grants, grant, 0, client)
    }

    /// `None`: it has expired, or has been used before. Used twice, it may have been stolen, so none of that grant's work any more.
    pub fn refresh(&self, token: &str, client: &str) -> Result<Option<(String, String)>> {
        let Some(Token::Refresh { grant, turn, client: whose }) = self.read(token) else { return Ok(None) };
        let mut grants = self.grants.lock().unwrap();
        let Some(last) = grants.get(&grant).filter(|g| whose == client && g.at + SESSION_LASTS > now()).cloned() else { return Ok(None) };
        let lost = turn + 1 == last.turn && last.at + LOST_ANSWER > now();
        if turn != last.turn && !lost {
            grants.remove(&grant);
            self.keep(&grants)?;
            return Ok(None);
        }
        self.next(&mut grants, grant, turn + 1, client).map(Some)
    }

    fn next(&self, grants: &mut BTreeMap<String, Grant>, grant: String, turn: u64, client: &str) -> Result<(String, String)> {
        grants.insert(grant.clone(), Grant { turn, at: now() });
        self.keep(grants)?;
        let refresh = Token::Refresh { grant, turn, client: client.into() };
        Ok((self.sign(&Token::Access { until: now() + ACCESS_LASTS }), self.sign(&refresh)))
    }

    fn keep(&self, grants: &BTreeMap<String, Grant>) -> Result<()> {
        Ok(write_private(&self.grants_file, &serde_json::to_string(grants)?)?)
    }
}
