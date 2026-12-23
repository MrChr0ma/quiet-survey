//! Files that are neither text nor programs: network captures and media.

/// A file made for a tool. `cat` shows noise, `strings` the readable parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Data {
    /// Read by `tcpdump -r`.
    Capture(Vec<Packet>),
    /// Read by `exiftool`.
    Media(Media),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub time: String,
    /// `tcp`, `udp` or `arp`.
    pub protocol: &'static str,
    /// Address and port. The port is 0 when the protocol has none.
    pub from: (String, u16),
    pub to: (String, u16),
    pub summary: String,
    /// Readable text carried by the packet, shown by `tcpdump -A`.
    pub payload: Vec<String>,
}

impl Packet {
    pub fn line(&self) -> String {
        if self.protocol == "arp" {
            return format!("{} ARP, {}", self.time, self.summary);
        }
        let end = |(address, port): &(String, u16)| format!("{address}.{port}");
        format!(
            "{} IP {} > {}: {}",
            self.time,
            end(&self.from),
            end(&self.to),
            self.summary
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    /// The first readable bytes of the format.
    pub magic: &'static str,
    /// Names and values, in the order of the file.
    pub tags: Vec<(&'static str, String)>,
    /// Other readable text, that a viewer does not show.
    pub texts: Vec<String>,
}

impl Data {
    pub fn strings(&self) -> Vec<String> {
        match self {
            Data::Capture(packets) => packets
                .iter()
                .flat_map(|packet| packet.payload.iter().cloned())
                .collect(),
            Data::Media(media) => {
                let mut found = vec![media.magic.to_string()];
                found.extend(media.tags.iter().map(|(_, value)| value.clone()));
                found.extend(media.texts.iter().cloned());
                found
            }
        }
    }

    /// What `cat` shows: noise around the readable parts.
    pub fn raw_content(&self) -> String {
        format!("?? {}??\n", self.strings().join("?? "))
    }

    pub fn size(&self) -> usize {
        match self {
            Data::Capture(packets) => 24 + packets.len() * 96,
            Data::Media(_) => 184_320,
        }
    }
}
