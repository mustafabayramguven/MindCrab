# DayCrab (Android): günlük görevler, takvim, alışkanlıklar ve widget'lar

DayCrab, eski MindCrab Android uygulamasının görev ve takvim kısmından ayrılmış küçük
bir uygulamadır. Aynı repoda `android/daycrab` altında durur, kendi APK'si
(`daycrab-android.apk`) ayrı derlenir ve MindCrab sunucusuna aynı API ile bağlanır.
Sunucuda hiçbir şey değişmedi: görevler kasadaki (vault) Markdown notlarda, alışkanlıklar
`DayCrab/Habits.md` içinde düz metin olarak durur, Obsidian ve web aynı satırları görür.

Neden ve hangi uygulamalardan ne alındığı: [daycrab-research.md](daycrab-research.md).
Görev satırı biçimi: [calendar-tasks.md](calendar-tasks.md).

## Yapı

| Parça | Yer | Ne yapar |
| --- | --- | --- |
| Çekirdek (Rust) | `android/core` (`mindcrab-core`, UniFFI) | Eşitleme, çevrimdışı kuyruk, görev ağacı, zincir, alışkanlıklar, Türkçe doğal dil, istatistik |
| Uygulama | `android/daycrab` (`app.daycrab`) | Compose ekranları: Bugün, Takvim, Alışkanlıklar, İstatistik, Ayarlar |
| Widget'lar | `android/daycrab/.../widget` (Glance) | Bugün, Büyük görev, Zincir, Alışkanlıklar, Hızlı ekle |

Mantığın tamamı Rust çekirdekte; Kotlin tarafı yalnızca gösterir ve çağırır.

## Özellikler

- **Hızlı ekleme, Türkçe:** "yarın saat 10 ders çalış #okul !!" tarihi, saati, etiketi ve
  önceliği ayırır, kalan metin başlık olur. Alt görevler satır satır yazılabilir.
  Sayılar, kesirler ("1/2 kg"), "pazar" (market bağlamında) ve yemek kelimeleri tarih
  sanılmaz.
- **Büyük görev + alt görevler:** her alt görev hem uygulamada hem Büyük görev
  widget'ında tek tek işaretlenir; widget'tan alt görev de eklenir.
  Görevin altına girintili yazılmış düz maddeler (`- Squat 4×5`, kutusuz) da
  alt görev sayılır. Biri ilk kez işaretlenince ya da düzenlenince notta o satır
  kutulu hale gelir (`- [x] Squat 4×5 ✅ tarih`); dokunulmayan satırlar olduğu
  gibi kalır. Büyük görev widget'ının seçim listesinde yalnızca alt görevi olan
  görevler çıkar. Bu şimdilik telefon uygulamasında: web ve MCP düz maddeleri
  görev olarak listelemez.
- **Zincir:** bir günde en az bir görev bitirmek veya iyi bir alışkanlığı tutmak zinciri
  sürdürür. Ayda 2 dondurma hakkı, haftalık hedef, 7/30/100/365. günde kutlama.
- **Alışkanlıklar:** işaretli, sayılı (widget'tan +1), haftalık hedefli ve kötü alışkanlık.
  Her birinin yükselip alçalan puanı ve ısı haritası var; bir kaçırma sıfırlamaz.
- **Takvim:** saat saat gün çizelgesi, sürükle bırak ile gün ve saat değiştirme.
- **Tekrarlayan görevler:** "every monday" gibi kurallar; bitince bir sonraki oluşur,
  "when done" kuralında çift kopya oluşmaz.
- **Dünden kalanlar:** gecikmiş görevleri tek dokunuşla bugüne taşıma.
- **Akıllı listeler:** Bugün, Yarın, Bu hafta, Gecikmiş, Yaklaşan, Tarihsiz; etiket ve önceliğe göre süzme.
- **Sabah planı ve akşam özeti** bildirimleri, **haftalık istatistik ve grafikler**.
- **Öncelik renkleri ve etiketler** her yerde aynı.

İstenmeyenler eklenmedi: Şimdi/Sonra widget'ı, şablonlar, Pomodoro, titreşim/ses,
Google Takvim içe aktarma.

## Widget'lar

| Widget | Boyut | Ne var |
| --- | --- | --- |
| Bugün | 2x2 ve üstü, büyüdükçe daha çok satır | Bugünün listesi, dokununca işaretlenir; kısa bir parlama ile onay |
| Büyük görev | 3x3 ve üstü | Seçilen projenin alt görevleri, her biri ayrı işaretlenir, + ile alt görev |
| Zincir | 2x2 | Gün sayısı ve bugün tutuldu mu |
| Alışkanlıklar | 3x2 ve üstü | İşaret veya +1, haftalık ilerleme |
| Hızlı ekle | 1x1 | Uygulamayı açmadan ekleme penceresi |

Widget'lar her işlemden sonra hemen yenilenir. Gece yarısı, saat veya saat dilimi
değişince de (`DayChangeReceiver`) yenilenirler. Glance'ta animasyon olmadığı için
işaretlemede kısa bir renk parlaması ve resim geçişi kullanılır.

## Önceki widget hatalarının düzeltmeleri

- Büyük görev widget'ında bazı satırlara dokunulamaması: satır kimlikleri Glance'ın ayrılmış
  aralığına düşüyordu; artık hep pozitif.
- Aynı metinli iki görevde listenin çökmesi: satır anahtarı artık `dosya#satır`.
- Hızlı art arda dokunuşlarda işaretlerin kaybolması: çekirdekte yazma kilidi.
- Sunucuda satır kayınca düzenlemenin sessizce düşmesi: gönderilirken satır yeniden
  bulunup bir kez daha denenir.
- Pencere kapanınca kaydın yarım kalması: kayıtlar süreç boyu yaşayan bir kapsamda çalışır.

## Testler

- `cd android/core && cargo test`: 37 birim testi (paralel işaretleme, tekrar, Türkçe
  ayrıştırma, zincir, alışkanlık puanı dahil).
- `cargo run --example server_check -- <url> <token> <kasa>`: çekirdeği gerçek bir MindCrab
  sunucusuna karşı uçtan uca dener (eşitleme, işaretleme, alt görev, takvim taşıma,
  alışkanlık, taşıma, istatistik) ve sunucudaki dosyaları kontrol eder.
- CI `daycrab-e2e` işi: emülatörde (API 34) tohumlanmış bir kasayla uygulamayı ve
  widget'ları açar, ekran görüntüsü alır, widget'tan işaretler ve sunucudaki notun
  değiştiğini doğrular. Görüntüler `daycrab-e2e-screens` artifact'ında.

## Bilinen sınırlar

- `✅` tarihini telefon belirler: telefon dokunulduğu anki günü (telefonun saat dilimiyle)
  gönderir, sunucu onu yazar. Gece 23:59'da internetsiz yapılan, sabah gönderilen işaret de
  o günde kalır. Bunun için sunucunun yeni imajı gerekir; eski sunucu bu alanı yok sayar ve
  kendi gününü yazar. Gün gelmezse (web, eski uygulama) sunucu `TZ` ortam değişkenine bakar,
  compose dosyasında `TZ: Europe/Istanbul` olmalı.
- Telefondan alt görevli ilk görev o günün notunu şablonsuz oluşturur (`/append`).
  Ayrı `apps/daycrab` sunucusunda `/append` yok; DayCrab ana MindCrab sunucusuyla kullanılır.
- Satır kaymasında aynı metinli iki görev varsa yeniden bulma yanlış olanı seçebilir.
- "Bugüne taşı" kasadaki tüm gecikmiş görevlere bugünün tarihini yazar.
- Takvimde bırakınca kısa bir geri sıçrama görülebilir, kenarda otomatik kaydırma yok.
- Gerçek bir telefonda denenmedi: başlatıcıların widget boyutları, bildirim izni ve pil
  tasarrufunun gece yarısı yenilemesine etkisi emülatörden farklı olabilir.
- **İmza:** CI, APK'ları GitHub'daki dört `ANDROID_*` sırrı varsa hep aynı anahtarla
  imzalar, o zaman yeni sürüm eskisinin üstüne kurulur. Sırları bir kere kendi
  bilgisayarında `bash scripts/android-signing-key.sh` ile ekle (`gh` giriş yapmış
  olmalı). Anahtar `~/.config/mindcrab/android-signing` içinde kalır, repoya girmez;
  yedeğini al. Sır yoksa CI geçici anahtar kullanır ve android-latest notu bunu söyler:
  o zaman eskisini kaldırmadan yenisi kurulmaz. Sabit anahtara geçerken uygulamalar
  bir kere kaldırılıp kurulur.
