use crunch_core::BoxError;

use super::opf;
use crate::container::Package;

const PACKAGE_EXTENSION: &str = ".opf";

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    let mut package = Package::open(input)?;
    let root = package
        .names()
        .filter(|name| name.to_ascii_lowercase().ends_with(PACKAGE_EXTENSION))
        .min_by_key(|name| name.matches('/').count())
        .map(str::to_owned)
        .ok_or("the OEB package has no OPF file")?;
    opf::read(&mut package, &root)
}
