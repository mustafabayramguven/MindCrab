# StatCrab: YouTube, Instagram ve TikTok istatistikleri

StatCrab ayrı, isteğe bağlı küçük bir uygulama. Bağladığın hesapların sayılarını resmi
API'lerden düzenli olarak çeker ve MindCrab'deki `Sosyal/` klasörüne akıllı tablo olarak
yazar. Kurmazsan MindCrab hiçbir şey kaybetmez; kurarsan MindCrab'e yalnızca bir bağlantı
anahtarıyla yazar.

| Not | İçinde ne var |
| --- | --- |
| `Sosyal/Videolar.md` | Her video/gönderi bir satır: platform, başlık, tür (Short, Video, Reel, TikTok…), tarih, izlenme, beğeni, yorum, paylaşım, kaydetme, erişim, ortalama izlenme süresi, süre, link |
| `Sosyal/Hesaplar.md` | Hesap başına son durum: takipçi, toplam izlenme/beğeni, içerik sayısı, grafik |
| `Sosyal/Geçmiş.md` | Günde bir satır: takipçi ve izlenmenin zamanla değişimi, grafik |

Tablolara kendi sütunlarını ekleyebilirsin (ör. "Fikir", "Seri"); StatCrab yalnızca kendi
sütunlarını günceller. Sen aynı anda notu düzenliyorsan StatCrab bunu fark eder (not
özeti değişmişse yazmaz, yeniden okur) ve senin değişikliğini ezmez. Kod `apps/statcrab`
klasöründe.

## MindCrab'e nasıl bağlanır

StatCrab, MindCrab'in MCP adresine (`/mcp`) MindCrab'de açtığın bir **bağlantı anahtarıyla**
yazar. Bu anahtarı yalnızca `Sosyal` klasörüne sınırla: o zaman StatCrab başka hiçbir notu
okuyamaz ve değiştiremez (denendi: klasör dışına yazma "this connection may not change"
hatasıyla reddedilir, klasör dışındaki notlar ona yokmuş gibi görünür). Anahtarı istediğin
zaman MindCrab'den silip StatCrab'in erişimini kesebilirsin.

1. MindCrab'de **Ayarlar > Bağlantılar**'a git, yeni bağlantı ekle.
2. Adı `StatCrab`, klasörler: `Sosyal`. Salt okunur **yapma** (yazması gerekiyor).
   Bellek profili önemli değil, StatCrab bellek kullanmaz.
3. Çıkan `mcc_...` anahtarını kopyala; yalnızca bir kez gösterilir.
4. Bu anahtarı sunucudaki `.env` dosyasına `STATCRAB_MINDCRAB_KEY` olarak yaz.

Anahtarı başka bir klasöre sınırlarsan `STATCRAB_DIR`'i de o klasöre ayarla.

MindCrab kullanmıyorsan StatCrab notları düz bir Markdown klasörüne de yazabilir:
`STATCRAB_VAULT=/yol/klasor` (anahtar ve adres verme).

## Kurulum (Docker)

1. Her platform için bir geliştirici uygulaması aç ve anahtarlarını al (aşağıdaki bölümler).
2. Anahtarları sunucuda `docker-compose.yml` dosyasının yanındaki `.env` dosyasına yaz.
   `.env` repoda `.gitignore` içinde; hiçbir anahtarı repoya ya da nota koyma.
3. StatCrab'in veri klasörünü aç: `mkdir -p statcrab && sudo chown 1000:1000 statcrab`
4. `docker compose --profile stats pull statcrab && docker compose --profile stats up -d statcrab`
5. İlk açılışta giriş anahtarı üretilir: `docker logs statcrab` içinde görünür ve
   `statcrab/statcrab_token` dosyasına yazılır (istersen `.env`'de `STATCRAB_TOKEN` ver,
   en az 16 karakter).
6. Tarayıcıda StatCrab'i aç, anahtarla giriş yap, her platformda **Bağla**'ya bas ve izin
   ver. Birkaç saniye sonra notlar MindCrab'de dolar.

`.env` örneği (yalnızca kullandığın platformları doldur):

```sh
# MindCrab'de açtığın, Sosyal klasörüyle sınırlı bağlantı anahtarı
STATCRAB_MINDCRAB_KEY=mcc_...

# StatCrab'in tarayıcıdan açıldığı adres (OAuth dönüş adresi bundan yapılır)
STATCRAB_PUBLIC_URL=https://istatistik.ornek.com
STATCRAB_COOKIE_SECURE=true

STATCRAB_YT_CLIENT_ID=...apps.googleusercontent.com
STATCRAB_YT_CLIENT_SECRET=...

STATCRAB_IG_APP_ID=...
STATCRAB_IG_APP_SECRET=...
# ya da OAuth yerine Meta panelinden aldığın uzun ömürlü token:
# STATCRAB_IG_TOKEN=...

STATCRAB_TIKTOK_CLIENT_KEY=...
STATCRAB_TIKTOK_CLIENT_SECRET=...
```

Compose'daki `statcrab` hizmeti MindCrab'e Docker ağı içinden `http://mindcrab:3436`
ile ulaşır; MindCrab başka yerdeyse `STATCRAB_MINDCRAB_URL`'yi değiştir.

Dönüş (redirect) adresleri, her platformun panelinde birebir böyle kayıtlı olmalı:

- `https://ALAN/callback/youtube`
- `https://ALAN/callback/instagram`
- `https://ALAN/callback/tiktok`

Platformlar HTTPS ister. Dönüş adresini yalnızca senin tarayıcının açabilmesi yeter, yani
StatCrab'i internete açmak zorunda değilsin: bir ters vekil (Caddy) ya da yalnızca kendi
cihazlarından açılan `tailscale serve --https=8443 3441` gibi bir HTTPS adresi yeterli.

## YouTube

1. [Google Cloud Console](https://console.cloud.google.com/)'da bir proje aç.
2. **APIs & Services > Library**'den **YouTube Data API v3** ve **YouTube Analytics API**'yi etkinleştir.
3. **OAuth consent screen**: tür *External*. Kendi Google hesabını *Test users*'a ekle.
4. **Credentials > Create credentials > OAuth client ID**, tür *Web application*.
   *Authorized redirect URIs*'e `https://ALAN/callback/youtube` ekle.
5. Çıkan Client ID ve Client secret'ı `.env`'ye yaz.

Uygulama *Testing* durumundayken Google bağlantıyı 7 günde bir düşürür, her hafta yeniden
bağlaman gerekir. Kalıcı olsun istersen consent ekranında uygulamayı *In production*'a al.
Google'ın doğrulamadığı uygulamalarda giriş sırasında bir uyarı çıkar; kendi hesabın için
devam edebilirsin.

Veri: abone, toplam izlenme, son videoların izlenme/beğeni/yorum sayısı; Analytics izni
varsa ortalama izlenme süresi, paylaşım ve Shorts bilgisi.

## Instagram

Hesabın **Business** ya da **Creator** (profesyonel) olmalı. Kişisel hesap API'ye kapalı.

1. [Meta for Developers](https://developers.facebook.com/)'ta bir uygulama aç ve
   **Instagram API with Instagram Login** kullanımını ekle.
2. Instagram hesabını uygulamaya ekle (geliştirme modunda tester olarak).
3. Bu üründeki **Instagram app ID** ve **Instagram app secret**'ı `.env`'ye yaz (Facebook
   uygulama kimliği değil). OAuth dönüş adresine `https://ALAN/callback/instagram` yaz.
4. İzinler: `instagram_business_basic`, `instagram_business_manage_insights`.

Kolay yol: aynı panelden hesabın için bir token üretip `STATCRAB_IG_TOKEN` olarak yazabilirsin;
o zaman **Bağla** adımı gerekmez. Uzun ömürlü token 60 gün geçerli, StatCrab haftada bir
yeniler.

Veri: takipçi, takip, gönderi sayısı; gönderi/Reel başına beğeni, yorum ve (izin varsa)
izlenme, erişim, kaydetme, paylaşım.

## TikTok

1. [TikTok for Developers](https://developers.tiktok.com/)'ta bir uygulama aç.
2. **Login Kit** ve **Display API** ürünlerini ekle. İzinler: `user.info.basic`,
   `user.info.profile`, `user.info.stats`, `video.list`.
3. Web için dönüş adresine `https://ALAN/callback/tiktok` yaz.
4. **Client key** ve **Client secret**'ı `.env`'ye yaz.

TikTok uygulamaları canlıya çıkmadan önce inceleme ister. İnceleme bitene kadar
*Sandbox*'ta kendi hesabını hedef kullanıcı olarak ekleyip deneyebilirsin. Erişim tokenı
24 saat, yenileme tokenı 1 yıl geçerli; StatCrab ikisini de kendisi yeniler.

Veri: takipçi, takip, toplam beğeni, video sayısı; video başına izlenme, beğeni, yorum,
paylaşım ve süre.

## Ayarlar

| Değişken | Varsayılan | Ne işe yarar |
| --- | --- | --- |
| `STATCRAB_MINDCRAB_URL` | | MindCrab adresi, ör. `http://mindcrab:3436` |
| `STATCRAB_MINDCRAB_KEY` | | MindCrab bağlantı anahtarı (`mcc_...`) |
| `STATCRAB_VAULT` | | MindCrab yerine notların yazılacağı düz klasör |
| `STATCRAB_DATA` | `./data` | Platform tokenları ve giriş anahtarı burada durur |
| `STATCRAB_TOKEN` | üretilir | Sayfanın giriş anahtarı (en az 16 karakter) |
| `STATCRAB_PORT` / `STATCRAB_HOST` | `3441` / `0.0.0.0` | Dinlenen adres |
| `STATCRAB_COOKIE_SECURE` | `false` | HTTPS arkasındaysa `true` |
| `STATCRAB_PUBLIC_URL` | istek adresi | OAuth dönüş adresinin başı |
| `STATCRAB_INTERVAL` | `360` | Kaç dakikada bir çekilsin (en az 15) |
| `STATCRAB_MAX_ITEMS` | `200` | Platform başına en yeni kaç içerik |
| `STATCRAB_DIR` | `Sosyal` | Notların yazılacağı klasör |

Hiçbir platformun anahtarı yoksa yalnızca sayfa açılır, hiçbir şey çekilmez.
`statcrab fetch` bir kez çekip çıkar (ör. cron için).

## Güvenlik

- Uygulama anahtarları ve MindCrab anahtarı yalnızca ortam değişkenlerinden okunur.
- MindCrab anahtarı tek klasörle sınırlı olduğu için StatCrab ele geçse bile yalnızca
  `Sosyal/` notlarına dokunabilir. Anahtarı MindCrab'den silmek erişimi hemen keser.
- Hesap tokenları `STATCRAB_DATA/social_tokens.json` dosyasında, yalnızca sahibinin
  okuyabildiği izinle (0600) durur; notlara yazılmaz. Bağlantıyı kesmek için sayfadaki
  **Bağlantıyı kes** düğmesi tokenı siler.
- StatCrab platformlardan yalnızca okuma izni ister: paylaşım yapamaz, yorum yazamaz.
- Sayfa giriş ister (çerez HttpOnly, SameSite=Strict; yanlış denemeler yavaşlatılır).
  Dönüş adresi herkese açıktır ama yalnızca StatCrab'in 15 dakika içinde verdiği tek
  seferlik `state` ile çalışır.

## Bellek

1 GB RAM'li sunucu için tasarlandı: çekim tek, küçük (512 KB yığın) bir arka plan iş
parçacığında çalışır. Ölçüm (yayın derlemesi, MindCrab'e anahtarla yazarken, 200 videoluk
YouTube çekimi):

| Durum | Bellek (RSS) |
| --- | --- |
| StatCrab boşta | 6,8 MB |
| 200 video çekip MindCrab'e yazdıktan sonra | 8,8 MB |

MindCrab'in kendisi bundan etkilenmez; istatistik kodu artık MindCrab'in içinde değil.

## Sorun giderme

- Sayfadaki her platform kartı son başarılı çekimi, hatayı ve uyarıları gösterir. Aynı
  bilgiyi JSON olarak `GET /api/status` verir (`Authorization: Bearer <giriş anahtarı>`);
  `POST /refresh` hemen çeker.
- "MindCrab refused the key": anahtar silinmiş ya da yanlış kopyalanmış.
- "this connection may not change ...": anahtarın klasörü `STATCRAB_DIR` ile aynı değil.
- "redirect_uri mismatch": paneldeki adres `STATCRAB_PUBLIC_URL` + `/callback/<platform>`
  ile birebir aynı olmalı (http/https, sondaki eğik çizgi dahil).
- YouTube her hafta kopuyorsa uygulama hâlâ *Testing* durumunda.
- Instagram "insights unavailable" uyarısı: hesap profesyonel değil ya da insights izni verilmedi.
- `docker logs statcrab` her çekimi anlatır.
