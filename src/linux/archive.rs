//! Read only the release executable. Never extract archive paths to the filesystem.

use flate2::read::GzDecoder;
use std::io::{self, Read};

const BINARY: &str = "TabWheel-linux-x86_64/tabwheel";

pub fn binary(tarball: &[u8]) -> io::Result<Vec<u8>> {
    let data = GzDecoder::new(tarball).take(crate::update::MAX_DOWNLOAD_BYTES);
    let mut archive = tar::Archive::new(data);
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.path_bytes().as_ref() != BINARY.as_bytes() {
            continue;
        }
        let size = entry.size();
        if !entry.header().entry_type().is_file() || !(1024..=crate::update::MAX_DOWNLOAD_BYTES).contains(&size) {
            break;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        if bytes.len() as u64 == size && bytes.starts_with(b"\x7fELF") {
            return Ok(bytes);
        }
        break;
    }
    Err(io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(path: &str, kind: tar::EntryType, data: &[u8]) -> Vec<u8> {
        let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gzip);
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_size(data.len() as u64);
        tar.append_data(&mut header, path, data).unwrap();
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn only_accept_the_packaged_regular_executable() {
        let mut elf = vec![0; 1024];
        elf[..4].copy_from_slice(b"\x7fELF");
        let regular = tar::EntryType::Regular;
        assert_eq!(binary(&package(BINARY, regular, &elf)).unwrap(), elf);
        assert!(binary(&package("elsewhere/tabwheel", regular, &elf)).is_err());
        assert!(binary(&package(BINARY, tar::EntryType::Symlink, &elf)).is_err());
        assert!(binary(&package(BINARY, regular, &elf[..100])).is_err());
        assert!(binary(&package(BINARY, regular, &[0; 1024])).is_err());
        assert!(binary(b"invalid archive").is_err());
    }
}
