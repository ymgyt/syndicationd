macro_rules! define_uuid_id {
    ($(#[$attr:meta])* $vis:vis struct $name:ident;) => {
        define_uuid_id! { $(#[$attr])* $vis struct $name; generate = now_v7; }
    };
    ($(#[$attr:meta])* $vis:vis struct $name:ident; generate = $generate:ident;) => {
        $(#[$attr])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        #[serde(transparent)]
        $vis struct $name(uuid::Uuid);

        impl $name {
            /// Generates a new UUID.
            pub fn generate() -> Self {
                Self(uuid::Uuid::$generate())
            }

            pub fn as_uuid(&self) -> uuid::Uuid {
                self.0
            }
        }

        impl From<uuid::Uuid> for $name {
            fn from(id: uuid::Uuid) -> Self {
                Self(id)
            }
        }

        impl std::str::FromStr for $name {
            type Err = uuid::Error;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                value.parse().map(Self)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Display::fmt(&self.0, f)
            }
        }
    };
}

pub(crate) use define_uuid_id;
