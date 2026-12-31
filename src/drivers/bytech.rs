//! Bytech V3 keyboards. Only the battery request is encoded here.
//! https://github.com/HeyOkay/HaloBattery/blob/ee15d11bf5a360d84db7ef44b9a38930b18ec0fb/docs/protocols.md#L5095-L5142
//! https://github.com/OpenMouse-Project/keyboard-protocol/blob/fe76666a7e9fc35565e73ebe6b6e36b4926a1912/docs/aula-support.md
//! https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/0b52cbf77a3dcf62255b8d557134c2c61e344070/DEVICES.md#L264

use super::polite::{self, Answer};
use super::{Driver, id_of};
use crate::hid::{self, Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading};
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "bytech", supports, read };

const VGN: u16 = 0x391d;
const HERO: u16 = 0x106c;
const XS: &str = "AULA HERO 68 XS";

fn keyboard(device: &HidDevice) -> Option<Reading> {
    let (receiver, name, certain) = match (device.vendor, device.product) {
        (0x372e, HERO) => {
            // The product number alone cannot tell which keyboard came with this receiver.
            let label = device.label.to_ascii_lowercase();
            let name = match label.as_str() {
                "aula hero 68 air" => "AULA HERO 68 Air",
                "aula hero 68 xs" => XS,
                "aula hero 75 he" => "AULA HERO 75 HE",
                _ => "AULA HERO keyboard",
            };
            (HERO, name, false)
        }
        (0x372e, 0x103e) => (HERO, XS, true),
        // https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/1339#issuecomment-7912056236
        // https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/0b52cbf77a3dcf62255b8d557134c2c61e344070/src/drivers/atk_hub.rs#L50-L53
        (0x373b, 0x1242) => (device.product, "ATK A87 Ultra", true),
        (0x373b, 0x1244) => (device.product, "ATK A98 Ultra", true),
        (0x373b, 0x124b) => (device.product, "ATK V75X Ultra", false),
        (0x373b, 0x1255) => (device.product, "ATK RS8 Neo", false),
        // https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/pull/4390
        // https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4284
        // https://github.com/wushuai0802/myfinder-device-battery/blob/26d75aa/engine/providers/vgn_v4_keyboard.py#L1-L23
        // https://github.com/battery-hub/battery-hub/blob/3dbfdd4/src/main/hid/drivers/table-more.js#L225-L227
        (VGN, 0x2a03 | 0x200b) => (0x2a03, "VGN V98Pro V4 8K", device.product == 0x2a03),
        (VGN, 0x2a04 | 0x200c) => (0x2a04, "VGN V98Pro V4 1K", device.product == 0x2a04),
        (VGN, 0x2a0a | 0x201c) => (0x2a0a, "VGN V98Pro V4 TIMI", false),
        (VGN, 0x2a06 | 0x2015) => (0x2a06, "VGN V87Pro V2", false),
        (VGN, 0x2a08 | 0x2018) => (0x2a08, "VGN V108Pro", false),
        _ => return None,
    };
    let reading = Reading::new(id_of(device.vendor, receiver), name, Kind::Keyboard).wired(receiver != device.product);
    Some(if certain { reading } else { reading.unsure() })
}

fn channel(c: &Collection, direct: bool) -> bool {
    let size = if direct { 64 } else { 20 };
    let caps = c.caps;
    (caps.page, caps.usage, caps.input, caps.output) == (0xff60, 0x61, size, size)
}

fn supports(device: &HidDevice) -> bool {
    device.bus == Bus::Usb && keyboard(device).is_some_and(|k| device.has(|c| channel(c, k.wired || device.vendor == VGN)))
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(blank) = keyboard(device) else { return Vec::new() };
    let end = Instant::now() + Duration::from_millis(930);
    polite::read(device, polite::USUAL, blank.clone(), |_| {
        let direct = blank.wired || device.vendor == VGN;
        let Some(mut port) = device.open(Access::Talk, |c| channel(c, direct)) else { return Answer::Silence };
        port.flush();
        let aula = device.vendor == 0x372e;
        let reply = if direct { single(&mut *port, end, aula, device.is(VGN, 0x2a04)) } else { radio(&mut *port, end, aula) };
        match reply {
            Some((level, power)) => Answer::Is(blank.level(level).power(power)),
            None => Answer::Silence,
        }
    })
}

fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().copied().fold(0, u8::wrapping_add)
}

const LEVEL: [u8; 6] = [9, 0x87, 0, 0, 1, 0];
const REPLY: [u8; 7] = [9, 0x87, 0, 0, 1, 0, 2];

fn decode(packet: &[u8], aula: bool, tag: u8) -> Option<(u8, Power)> {
    let mut prefix = REPLY;
    prefix[4] = tag;
    if packet.len() != 64 || !packet.starts_with(&prefix) || sum(packet) != 0xff {
        return None;
    }
    let level = packet[7];
    let power = match packet[8] {
        flags if aula && flags & 0x0f != 0 => Power::Full,
        flags if flags & 0xf0 != 0 => Power::Charging,
        _ => Power::OnBattery,
    };
    (1..=100).contains(&level).then_some((level, power))
}

fn left(end: Instant) -> Duration {
    end.saturating_duration_since(Instant::now())
}

fn send(port: &mut dyn Port, end: Instant, bytes: &[u8]) -> Option<()> {
    port.write_with_timeout(bytes, left(end)).then_some(())
}

fn single(port: &mut dyn Port, end: Instant, aula: bool, untagged: bool) -> Option<(u8, Power)> {
    let mut packet = [0; 64];
    packet[..6].copy_from_slice(&LEVEL);
    // The 2A04 receiver echoes a zero at offset four.
    if untagged {
        packet[4] = 0;
    }
    packet[63] = !sum(&packet[..63]);
    send(port, end, &packet)?;
    hid::wait_for(port, left(end), &mut |r| decode(r, aula, packet[4]))
}

// Header bytes 2..4 carry the three bits of the sequence number in their top bits.
// These are the five headers for this one request, in order, starting at sequence 1.
const HEADERS: [[u8; 3]; 5] = [[5, 1, 0x8e], [5, 0x82, 14], [5, 0x83, 0x8e], [0x85, 4, 14], [0x85, 5, 0x88]];

fn receipt(header: &[u8]) -> [u8; 6] {
    let mut ack = [9, 0x66, header[2], header[3], header[4] & 0x80, 0];
    ack[5] = sum(&ack[1..5]);
    ack
}

fn radio(port: &mut dyn Port, end: Instant, aula: bool) -> Option<(u8, Power)> {
    for (i, header) in HEADERS.iter().enumerate() {
        let mut frame = [0; 20];
        frame[..2].copy_from_slice(&[9, 0x66]);
        frame[2..5].copy_from_slice(header);
        if i == 0 {
            frame[5..11].copy_from_slice(&LEVEL);
        } else if i == 4 {
            frame[12] = 0x6e;
        }
        let check = 5 + usize::from(header[2] & 0x7f);
        frame[check] = sum(&frame[1..check]);
        send(port, end, &frame)?;
        let ack = receipt(&frame);
        hid::wait_for(port, left(end).min(Duration::from_millis(150)), &mut |r| r.starts_with(&ack).then_some(()))?;
    }

    // Only acknowledge the ordered fragments of a battery reply. Other programs
    // and unsolicited notifications can share this collection.
    let mut packet = [0; 64];
    packet[0] = 9;
    let mut next = None;
    for index in 1..=5 {
        let (frame, seq) = hid::wait_for(port, left(end), &mut |r| {
            let frame: [u8; 20] = r.try_into().ok()?;
            let n = if index == 5 { 7 } else { 14 };
            let seq = (frame[2] >> 7) * 4 + (frame[3] >> 7) * 2 + (frame[4] >> 7);
            if frame[..2] != [9, 0x66]
                || frame[2] & 127 != 5
                || frame[3] & 127 != index
                || frame[4] & 127 != n
                || next.is_some_and(|s| s != seq)
                || (index == 1 && !frame[5..].starts_with(&REPLY[1..]))
            {
                return None;
            }
            let check = 5 + usize::from(n);
            (frame[check] == sum(&frame[1..check])).then_some((frame, seq))
        })?;
        let pos = 1 + 14 * usize::from(index - 1);
        let count = (64 - pos).min(14);
        packet[pos..pos + count].copy_from_slice(&frame[5..5 + count]);
        next = Some((seq + 1) & 7);
        send(port, end, &receipt(&frame))?;
    }
    decode(&packet, aula, REPLY[4])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::Caps;
    use crate::hid::fake::{self, Step, Step::*, hex};

    const RADIO: Caps = Caps { page: 0xff60, usage: 0x61, input: 20, output: 20, feature: 0 };
    const CABLE: Caps = Caps { input: 64, output: 64, ..RADIO };

    fn simulate(vid: u16, pid: u16, caps: Caps, label: &str, steps: &[Step]) -> Reading {
        let mut d = fake::device(vid, pid, caps, steps);
        d.label = label.into();
        assert!(supports(&d));
        let reading = read(&d).remove(0);
        assert!(d.fake.as_ref().is_some_and(|s| s.left() == 0));
        reading
    }

    fn exchange() -> Vec<Step> {
        vec![
            Write(hex("09 66 05 01 8e 09 87 00 00 01 00 00 00 00 00 00 00 00 00 8b")),
            Input(hex("09 66 05 01 80 ec")),
            Write(hex("09 66 05 82 0e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 fb")),
            Input(hex("09 66 05 82 00 ed")),
            Write(hex("09 66 05 83 8e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 7c")),
            Input(hex("09 66 05 83 80 6e")),
            Write(hex("09 66 85 04 0e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 fd")),
            Input(hex("09 66 85 04 00 ef")),
            Write(hex("09 66 85 05 88 00 00 00 00 00 00 00 6e e6")),
            Input(hex("09 66 85 05 80 70")),
            Input(hex("09 66 85 01 0e 87 00 00 01 00 02 4a 10 00 00 00 00 00 00 de")),
            Write(hex("09 66 85 01 00 ec")),
            Input(hex("09 66 85 02 8e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 7b")),
            Write(hex("09 66 85 02 80 6d")),
            Input(hex("09 66 85 83 0e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 7c")),
            Write(hex("09 66 85 83 00 6e")),
            Input(hex("09 66 85 84 8e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 fd")),
            Write(hex("09 66 85 84 80 ef")),
            Input(hex("09 66 05 05 07 00 00 00 00 00 00 12 89")),
            Write(hex("09 66 05 05 00 70")),
        ]
    }

    #[test]
    fn shared_hero_receiver_does_not_guess_a_model() {
        for label in ["AULA HERO 68 Air", "AULA HERO 68 XS", "AULA HERO 75 HE", "8K Wireless Receiver"] {
            let r = simulate(0x372e, HERO, RADIO, label, &exchange());
            assert_eq!((r.level, r.power, r.certain, r.wired), (Some(74), Power::Charging, false, false));
            assert_eq!(&*r.name, if label.starts_with("8K") { "AULA HERO keyboard" } else { label });
        }
    }

    #[test]
    fn radio_stops_at_a_missing_receipt_and_ignores_unrelated_traffic() {
        let mut steps = exchange();
        steps[1] = Input(hex("09 66 05 01 80 ed"));
        steps[2] = Silence;
        assert_eq!(simulate(0x372e, HERO, RADIO, "", &steps[..3]).level, None);
        let mut steps = exchange();
        steps[10] = Input(hex("09 66 85 01 0e 88 00 00 01 00 02 4a 10 00 00 00 00 00 00 df"));
        steps[11] = Silence;
        assert_eq!(simulate(0x372e, HERO, RADIO, "", &steps[..12]).level, None);
        let mut steps = exchange();
        steps[18] = Input(hex("09 66 05 05 07 00 00 00 00 00 00 13 8a"));
        assert_eq!(simulate(0x372e, HERO, RADIO, "", &steps).level, None);
        assert!(!supports(&fake::device(0x372e, HERO, CABLE, &[])));
    }

    #[test]
    fn atk_levels_from_the_two_owners_and_unconfirmed_receivers() {
        // The owners reported the payload prefixes. The rest of the packets are simulated.
        for (pid, level, certain) in [(0x1242, 99, true), (0x1244, 74, true), (0x124b, 74, false), (0x1255, 74, false)] {
            let mut steps = exchange();
            let (first, last) =
                if level == 99 { ("63 00 00 00 00 00 00 00 e7", "09 80") } else { ("4a 00 00 00 00 00 00 00 ce", "22 99") };
            steps[10] = Input(hex(&format!("09 66 85 01 0e 87 00 00 01 00 02 {first}")));
            steps[18] = Input(hex(&format!("09 66 05 05 07 00 00 00 00 00 00 {last}")));
            let r = simulate(0x373b, pid, RADIO, "", &steps);
            assert_eq!((r.level, r.power, r.certain), (Some(level), Power::OnBattery, certain));
        }
        assert!(!supports(&fake::device(0x373b, 0x1242, CABLE, &[])));
    }

    #[test]
    fn vgn_receivers_and_cables_use_one_complete_packet() {
        for (receiver, cable) in [(0x2a03, 0x200b), (0x2a04, 0x200c), (0x2a0a, 0x201c), (0x2a06, 0x2015), (0x2a08, 0x2018)] {
            for pid in [receiver, cable] {
                let (tag, check, level, tail) = if pid == 0x2a04 { (0, 0x6f, 92, 0x11) } else { (1, 0x6e, 30, 0x4e) };
                let mut request = vec![0; 64];
                request[..5].copy_from_slice(&[9, 0x87, 0, 0, tag]);
                request[63] = check;
                let mut data = vec![0; 64];
                data[..9].copy_from_slice(&[9, 0x87, 0, 0, tag, 0, 2, level, 0]);
                data[63] = tail;
                let mut other = data.clone();
                other[4] ^= 1;
                other[63] = !sum(&other[..63]);
                let steps = [Write(request), Input(other), Input(data)];
                let r = simulate(VGN, pid, CABLE, "", &steps);
                assert_eq!((r.level, r.power, r.wired), (Some(level), Power::OnBattery, pid == cable));
                assert_eq!(r.certain, matches!(pid, 0x2a03 | 0x2a04));
                assert_eq!(r.id, id_of(VGN, receiver));
                assert!(!supports(&fake::device(VGN, pid, RADIO, &[])));
            }
        }
    }

    #[test]
    fn hero_xs_cable_has_one_report_and_the_same_identity() {
        let mut q = hex("09 87 00 00 01 00");
        q.resize(64, 0);
        q[63] = 0x6e;
        let mut answer = hex("09 87 00 00 01 00 02 4a 10");
        answer.resize(64, 0);
        let mut good = answer.clone();
        good[63] = 0x12;
        let steps = [Write(q), Input(answer), Input(good)];
        let r = simulate(0x372e, 0x103e, CABLE, "", &steps);
        assert_eq!((&*r.id, r.level, r.power, r.wired), ("372e:106c", Some(74), Power::Charging, true));
    }
}
