//! Motor: klavyeyi bulur, ayarı basar, efektleri saniyede 30 kare oynatır, fişten çekilip takılınca yeniden basar.

use crate::ayarlar::{Rgb, Sahne, BOLGE};
use crate::cihaz::Klavye;
use crate::efekt::{self, Motor as EfektMotoru};
use crate::ortak::Ortak;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn calistir(o: Arc<Ortak>) {
    #[cfg(windows)]
    let mut arayici = crate::cihaz::win::Arayici::yeni();
    #[cfg(windows)]
    let mut bul = move || arayici.bul().map(|k| Box::new(k) as Box<dyn Klavye>);
    #[cfg(not(windows))]
    let mut bul = || Some(Box::new(Sahte::default()) as Box<dyn Klavye>);

    let mut klavye: Option<Box<dyn Klavye>> = None;
    let mut son_arama = Instant::now() - Duration::from_secs(10);
    let mut efm = EfektMotoru::default();
    let mut son_kare = Instant::now();
    let mut son_gonderim = Instant::now() - Duration::from_secs(10);
    let mut son_surum = 0u64;
    let mut son_parlaklik_okuma = Instant::now();
    let mut son_parlaklik_yazma = Instant::now();
    let mut gonderilen_parlaklik: Option<u8> = None;
    let mut donanim_basildi = false;
    // 0xA3 cevabına ancak bir kez gönderdiğimiz değeri doğru okuduktan sonra güvenilir;
    // değişiklik de üst üste iki okumada aynı çıkmalı (yanlış okuma klavyeyi karartmasın).
    let mut okuma_dogrulandi = false;
    let mut aday: Option<u8> = None;

    while o.calisiyor.load(Ordering::SeqCst) {
        // Klavye yoksa 2 saniyede bir ara.
        if klavye.is_none() {
            if son_arama.elapsed() >= Duration::from_secs(2) {
                son_arama = Instant::now();
                klavye = bul();
                if klavye.is_some() {
                    crate::gunluk!("klavye bağlandı");
                    o.bagli.store(true, Ordering::SeqCst);
                    o.surum.fetch_add(1, Ordering::SeqCst);
                    gonderilen_parlaklik = None;
                    donanim_basildi = false;
                    okuma_dogrulandi = false;
                    aday = None;
                    son_parlaklik_okuma = Instant::now();
                }
            }
            if klavye.is_none() {
                // Klavye takılı olmasa da pencere açıkken renkler ve efektler önizlemede görünsün.
                let (sahne, acik) = {
                    let a = o.ayarlar.lock().unwrap();
                    (a.sahne.clone(), a.acik)
                };
                let gorunur = o.gorunur.load(Ordering::SeqCst);
                o.ses_aktif.store(gorunur && acik && efekt::muzik_mi(&sahne.efekt), Ordering::SeqCst);
                if gorunur {
                    let dt = son_kare.elapsed().as_secs_f32();
                    son_kare = Instant::now();
                    let ses = *o.ses.lock().unwrap();
                    let kare = onizleme(&mut efm, &sahne, acik, dt, &ses);
                    *o.kare.lock().unwrap() = kare;
                }
                let hareketli = gorunur && acik && efekt::hareketli_mi(&sahne.efekt);
                std::thread::sleep(Duration::from_millis(if hareketli { 33 } else { 100 }));
                continue;
            }
        }
        let k = klavye.as_mut().unwrap();

        let (sahne, parlaklik, acik) = {
            let a = o.ayarlar.lock().unwrap();
            (a.sahne.clone(), a.parlaklik, a.acik)
        };
        let surum = o.surum.load(Ordering::SeqCst);
        let yeni = surum != son_surum;
        son_surum = surum;
        let muzik = acik && efekt::muzik_mi(&sahne.efekt);
        o.ses_aktif.store(muzik, Ordering::SeqCst);

        let mut tamam = true;

        // Parlaklık: değiştiyse gönder.
        if gonderilen_parlaklik != Some(parlaklik) {
            tamam &= k.parlaklik(parlaklik);
            gonderilen_parlaklik = Some(parlaklik);
            son_parlaklik_yazma = Instant::now();
        }

        let dt = son_kare.elapsed().as_secs_f32();
        son_kare = Instant::now();
        let hareketli = acik && efekt::hareketli_mi(&sahne.efekt);

        if !acik {
            donanim_basildi = false;
            if yeni || son_gonderim.elapsed() >= Duration::from_secs(1) {
                let siyah = [Rgb::default(); BOLGE];
                tamam &= k.renk(&siyah);
                *o.kare.lock().unwrap() = siyah;
                son_gonderim = Instant::now();
            }
        } else if sahne.efekt == "donanim" {
            // Klavyenin kendi gökkuşağı: bir kez söylemek yeter, tekrar söylemek dalgayı baştan başlatır.
            if yeni || !donanim_basildi {
                tamam &= k.gokkusagi();
                donanim_basildi = true;
            }
            *o.kare.lock().unwrap() = onizleme(&mut efm, &sahne, true, dt, &efekt::Ses::default());
        } else {
            donanim_basildi = false;
            let ses = *o.ses.lock().unwrap();
            let kare = efm.kare(&sahne, dt, &ses);
            if hareketli || yeni || son_gonderim.elapsed() >= Duration::from_secs(1) {
                tamam &= k.renk(&kare);
                son_gonderim = Instant::now();
            }
            *o.kare.lock().unwrap() = kare;
        }

        // Fn+F11/F12 ile klavyeden değiştirilen parlaklığı uygulamaya da yansıt.
        if tamam && son_parlaklik_okuma.elapsed() >= Duration::from_secs(2) && son_parlaklik_yazma.elapsed() >= Duration::from_secs(2) {
            son_parlaklik_okuma = Instant::now();
            match k.parlaklik_oku() {
                Some(p) if Some(p) == gonderilen_parlaklik => {
                    okuma_dogrulandi = true;
                    aday = None;
                }
                Some(p) if okuma_dogrulandi && aday == Some(p) => {
                    crate::gunluk!("klavyeden parlaklık değişti: {}", p);
                    gonderilen_parlaklik = Some(p);
                    aday = None;
                    o.degistir(|a| a.parlaklik = p);
                    son_surum = o.surum.load(Ordering::SeqCst);
                }
                Some(p) if okuma_dogrulandi => aday = Some(p),
                _ => {}
            }
        }

        if !tamam {
            crate::gunluk!("klavyeye yazılamadı, çıkarılmış olabilir");
            klavye = None;
            o.bagli.store(false, Ordering::SeqCst);
            o.surum.fetch_add(1, Ordering::SeqCst);
            continue;
        }

        std::thread::sleep(Duration::from_millis(if hareketli { 33 } else { 50 }));
    }
}

/// Penceredeki klavye çiziminin 8 rengi.
fn onizleme(efm: &mut EfektMotoru, sahne: &Sahne, acik: bool, dt: f32, ses: &efekt::Ses) -> [Rgb; BOLGE] {
    if !acik {
        return [Rgb::default(); BOLGE];
    }
    if sahne.efekt == "donanim" {
        // Klavyenin kendi dalgasını yaklaşık çiz.
        let s = Sahne { efekt: "gokkusagi".into(), hiz: 1.6, ..sahne.clone() };
        return efm.kare(&s, dt, &efekt::Ses::default());
    }
    efm.kare(sahne, dt, ses)
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn klavyesiz_onizleme_renkleri_gosterir() {
        let mut efm = EfektMotoru::default();
        let sahne = crate::temalar::hazir()[0].sahne.clone();
        let ses = efekt::Ses::default();
        let kare = onizleme(&mut efm, &sahne, true, 0.03, &ses);
        assert!(kare.iter().all(|r| *r != Rgb::default()));
        assert!(onizleme(&mut efm, &sahne, false, 0.03, &ses).iter().all(|r| *r == Rgb::default()));
    }

    #[test]
    fn klavyesiz_yerlesik_dalga_bos_degil() {
        let mut efm = EfektMotoru::default();
        let sahne = Sahne { efekt: "donanim".into(), ..crate::temalar::hazir()[0].sahne.clone() };
        assert!(onizleme(&mut efm, &sahne, true, 0.03, &efekt::Ses::default()).iter().any(|r| *r != Rgb::default()));
    }
}

/// Linux deneme klavyesi: gelen kareleri saniyede bir günlüğe yazar.
#[cfg(not(windows))]
#[derive(Default)]
struct Sahte {
    son: Option<Instant>,
}

#[cfg(not(windows))]
impl Klavye for Sahte {
    fn renk(&mut self, c: &[Rgb; BOLGE]) -> bool {
        if self.son.map(|t| t.elapsed() > Duration::from_secs(1)).unwrap_or(true) {
            self.son = Some(Instant::now());
            crate::gunluk!("kare: {}", c.iter().map(|r| r.hex()).collect::<Vec<_>>().join(" "));
        }
        true
    }
    fn gokkusagi(&mut self) -> bool {
        crate::gunluk!("klavyenin kendi gökkuşağı");
        true
    }
    fn parlaklik(&mut self, p: u8) -> bool {
        crate::gunluk!("parlaklık {}", p);
        true
    }
    fn parlaklik_oku(&mut self) -> Option<u8> {
        None
    }
}
