#[derive(Debug, Clone, PartialEq, Eq)]
pub struct World {
    name: String,
}

impl World {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}
