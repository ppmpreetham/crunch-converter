use crunch_core::BoxError;

#[derive(Default)]
pub struct Entries {
    names: Vec<String>,
    contents: Vec<Vec<u8>>,
}

impl Entries {
    pub fn push(&mut self, name: impl Into<String>, content: Vec<u8>) {
        self.names.push(name.into());
        self.contents.push(content);
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.names
            .iter()
            .map(String::as_str)
            .zip(self.contents.iter().map(Vec::as_slice))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.names.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub(crate) fn single(&self) -> Result<&[u8], BoxError> {
        match self.contents.as_slice() {
            [content] => Ok(content),
            [] => Err("the archive is empty".into()),
            _ => Err("this format holds one file; pick a tar based format for many files".into()),
        }
    }

    pub(crate) fn into_contents(self) -> impl Iterator<Item = Vec<u8>> {
        self.contents.into_iter()
    }
}
