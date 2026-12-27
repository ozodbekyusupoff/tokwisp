//! Module docs.
use std::{collections::HashMap, path::Path};
mod parser;

/// Where the server listens.
#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub routes: HashMap<String, Vec<String>>,
    pub extra: Option<String>,
}

pub struct Point { pub x: f64, pub y: f64 }

pub const DEFAULT_PORT: u16 = 8080;
const SECRET_SALT: u8 = 7;

pub trait Load: Sized {
    type Error;
    fn load(path: &Path) -> Result<Self, Self::Error>;
}

impl Load for Config {
    type Error = String;

    /// Reads a file.
    fn load(path: &Path) -> Result<Self, String> {
        fn inner() {}
        Err(String::new())
    }
}

impl Config {
    pub async fn connect<'a, T>(
        &'a self,
        retries: usize,
    ) -> Result<T, String>
    where
        T: Default,
    {
        Ok(T::default())
    }
    fn private(&self) {}
}

#[macro_export]
macro_rules! config { () => {}; }

pub enum Level { Low, High }

#[cfg(test)]
mod tests {
    #[test]
    fn works() {}
}
