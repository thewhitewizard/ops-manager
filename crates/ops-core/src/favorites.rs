//! Tunnels the user wants to open again in one click.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Result, store::JsonFile, tunnel::Target};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Favorite {
    pub alias: String,
    pub target: Target,
    pub name: String,
    /// How a browser opens it, if it can.
    pub scheme: Option<Scheme>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    Http,
    Https,
}

impl Favorite {
    fn leads_to(&self, alias: &str, target: &Target) -> bool {
        self.alias == alias && self.target == *target
    }
}

/// The list of favorites, in `tunnels.json`.
pub struct Favorites {
    file: JsonFile<Vec<Favorite>>,
}

impl Favorites {
    pub fn new(data: &Path) -> Self {
        Self {
            file: JsonFile::new(data.join("tunnels.json")),
        }
    }

    pub fn list(&self) -> Result<Vec<Favorite>> {
        self.file.read()
    }

    /// Adds a favorite, or replaces the one that leads to the same place.
    pub fn save(&self, favorite: Favorite) -> Result<()> {
        self.file.update(|favorites| {
            let known = favorites
                .iter_mut()
                .find(|known| known.leads_to(&favorite.alias, &favorite.target));
            match known {
                Some(known) => *known = favorite,
                None => favorites.push(favorite),
            }
            Ok(())
        })
    }

    pub fn delete(&self, alias: &str, target: &Target) -> Result<()> {
        self.file.update(|favorites| {
            favorites.retain(|favorite| !favorite.leads_to(alias, target));
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_one_favorite_for_each_place() {
        let directory = tempfile::tempdir().unwrap();
        let favorites = Favorites::new(directory.path());
        let favorite = |alias: &str, name: &str| Favorite {
            alias: alias.into(),
            target: Target::Address {
                host: "127.0.0.1".into(),
                port: 3000,
            },
            name: name.into(),
            scheme: Some(Scheme::Http),
        };
        favorites.save(favorite("pi", "grafana")).unwrap();
        favorites.save(favorite("pi", "Grafana")).unwrap();
        favorites.save(favorite("vps", "grafana")).unwrap();
        let list = favorites.list().unwrap();
        assert_eq!(
            list,
            [favorite("pi", "Grafana"), favorite("vps", "grafana")]
        );

        favorites.delete("pi", &list[0].target).unwrap();
        assert_eq!(favorites.list().unwrap(), [favorite("vps", "grafana")]);
    }
}
