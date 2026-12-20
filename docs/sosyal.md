# Sosyal istatistikler (YouTube, Instagram, TikTok)

MindCrab, bağladığın hesapların sayılarını resmi API'lerden düzenli olarak çeker ve
`Sosyal/` klasöründeki akıllı tablolara yazar:

| Not | İçinde ne var |
| --- | --- |
| `Sosyal/Videolar.md` | Her video/gönderi bir satır: platform, başlık, tür (Short, Video, Reel, TikTok…), tarih, izlenme, beğeni, yorum, paylaşım, kaydetme, erişim, ortalama izlenme süresi, süre, link |
| `Sosyal/Hesaplar.md` | Hesap başına son durum: takipçi, toplam izlenme/beğeni, içerik sayısı, grafik |
| `Sosyal/Geçmiş.md` | Günde bir satır: takipçi ve izlenmenin zamanla değişimi, grafik |

Tablolara kendi sütunlarını ekleyebilirsin (ör. "Fikir", "Seri"); MindCrab yalnızca kendi
sütunlarını günceller. Bu kod `apps/socialcrab` klasöründe; tam MindCrab onu içinde
çalıştırır, istersen tek başına da çalışır (aşağıda).

## Kısaca kurulum

1. Her platform için bir geliştirici uygulaması aç ve anahtarlarını al (aşağıdaki bölümler).
2. Anahtarları sunucudaki `docker-compose.yml` dosyasının yanındaki `.env` dosyasına yaz.
   Bu dosya `.gitignore` içinde, repoya girmez. Hiçbir anahtarı nota ya da repoya koyma.
3. `docker compose pull && docker compose up -d`
4. Tarayıcıda MindCrab'e giriş yap ve `https://ALAN-ADIN/api/social/page` sayfasını aç.
   Her platformda **Bağla**'ya bas, hesabınla izin ver. Birkaç saniye sonra notlar dolar.

`.env` örneği (yalnızca kullandığın platformları doldur):

```sh
# MindCrab'in dışarıdan görünen adresi (OAuth dönüş adresi bundan yapılır)
MINDCRAB_PUBLIC_URL=https://notlar.ornek.com

MINDCRAB_YT_CLIENT_ID=...apps.googleusercontent.com
MINDCRAB_YT_CLIENT_SECRET=...

MINDCRAB_IG_APP_ID=...
MINDCRAB_IG_APP_SECRET=...
# ya da OAuth yerine Meta panelinden aldığın uzun ömürlü token:
# MINDCRAB_IG_TOKEN=...

MINDCRAB_TIKTOK_CLIENT_KEY=...
MINDCRAB_TIKTOK_CLIENT_SECRET=...
```

Dönüş (redirect) adresleri, her platformun panelinde birebir böyle kayıtlı olmalı:

- `https://ALAN-ADIN/social/callback/youtube`
- `https://ALAN-ADIN/social/callback/instagram`
- `https://ALAN-ADIN/social/callback/tiktok`

Platformlar HTTPS ister. MindCrab bir ters vekil (Caddy vb., README'deki "Behind Caddy")
arkasında olmalı.

## YouTube

1. [Google Cloud Console](https://console.cloud.google.com/)'da bir proje aç.
2. **APIs & Services > Library**'den **YouTube Data API v3** ve **YouTube Analytics API**'yi etkinleştir.
3. **OAuth consent screen**: tür *External*. Kendi Google hesabını *Test users*'a ekle.
4. **Credentials > Create credentials > OAuth client ID**, tür *Web application*.
   *Authorized redirect URIs*'e `https://ALAN-ADIN/social/callback/youtube` ekle.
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
   uygulama kimliği değil). OAuth dönüş adresine `https://ALAN-ADIN/social/callback/instagram` yaz.
4. İzinler: `instagram_business_basic`, `instagram_business_manage_insights`.

Kolay yol: aynı panelden hesabın için bir token üretip `MINDCRAB_IG_TOKEN` olarak yazabilirsin;
o zaman **Bağla** adımı gerekmez. Uzun ömürlü token 60 gün geçerli, MindCrab haftada bir
yeniler.

Veri: takipçi, takip, gönderi sayısı; gönderi/Reel başına beğeni, yorum ve (izin varsa)
izlenme, erişim, kaydetme, paylaşım.

## TikTok

1. [TikTok for Developers](https://developers.tiktok.com/)'ta bir uygulama aç.
2. **Login Kit** ve **Display API** ürünlerini ekle. İzinler: `user.info.basic`,
   `user.info.profile`, `user.info.stats`, `video.list`.
3. Web için dönüş adresine `https://ALAN-ADIN/social/callback/tiktok` yaz.
4. **Client key** ve **Client secret**'ı `.env`'ye yaz.

TikTok uygulamaları canlıya çıkmadan önce inceleme ister. İnceleme bitene kadar
*Sandbox*'ta kendi hesabını hedef kullanıcı olarak ekleyip deneyebilirsin. Erişim tokenı
24 saat, yenileme tokenı 1 yıl geçerli; MindCrab ikisini de kendisi yeniler.

Veri: takipçi, takip, toplam beğeni, video sayısı; video başına izlenme, beğeni, yorum,
paylaşım ve süre.

## Ayarlar

| Değişken | Varsayılan | Ne işe yarar |
| --- | --- | --- |
| `MINDCRAB_SOCIAL_INTERVAL` | `360` | Kaç dakikada bir çekilsin (en az 15) |
| `MINDCRAB_SOCIAL_MAX_ITEMS` | `200` | Platform başına en yeni kaç içerik |
| `MINDCRAB_SOCIAL_DIR` | `Sosyal` | Notların yazılacağı klasör |
| `MINDCRAB_PUBLIC_URL` | istek adresi | OAuth dönüş adresinin başı |

Hiçbir platformun anahtarı yoksa özellik kapalıdır ve hiçbir şey çalışmaz.

## Güvenlik

- Uygulama anahtarları yalnızca ortam değişkenlerinden okunur.
- Hesap tokenları `vault/.mindcrab/social_tokens.json` dosyasında, yalnızca sahibinin
  okuyabildiği izinle (0600) durur; notlara yazılmaz. Vault'u bir yere yedekliyor ya da
  eşitliyorsan `.mindcrab/` klasörünü dışarıda tut. Bağlantıyı kesmek için sayfadaki
  **Bağlantıyı kes** düğmesi tokenı siler.
- MindCrab yalnızca okuma izni ister: paylaşım yapamaz, yorum yazamaz.
- Ayar sayfası ve **Bağla** giriş ister. Dönüş adresi herkese açıktır ama yalnızca
  MindCrab'in 15 dakika içinde verdiği tek seferlik `state` ile çalışır.

## Bellek

1 GB RAM'li sunucu için tasarlandı: her şey tek, küçük (512 KB yığın) bir arka plan
iş parçacığında çalışır. Ölçüm (yayın derlemesi, boş vault, 200 videoluk YouTube çekimi):

| Durum | Bellek (RSS) |
| --- | --- |
| MindCrab, sosyal kapalı | 15,7 MB |
| Sosyal açık, boşta | 16,0 MB |
| 200 video çekip yazdıktan sonra | 17,6 MB |
| Tek başına SocialCrab, çekimden sonra | 13,3 MB |

## Tek başına çalıştırmak (SocialCrab)

Tam MindCrab'i kullanıyorsan buna gerek yok. Yalnızca istatistikleri istiyorsan:

```sh
docker compose --profile features up -d socialcrab   # http://SUNUCU:3441
```

Tek başına uygulama `CRAB_VAULT`, `CRAB_TOKEN`, `SOCIALCRAB_PORT` (3441) ve yukarıdaki
`MINDCRAB_*` sosyal ayarlarını okur. Compose'da dışarıdan görünen adresi
`SOCIALCRAB_PUBLIC_URL` ile ver. `socialcrab fetch` bir kez çekip çıkar (ör. cron için).

Aynı vault'ta hem tam MindCrab'i hem SocialCrab'i anahtarlarla çalıştırma: ikisi de aynı
notlara yazar. Birini seç.

## Sorun giderme

- Sayfadaki her platform kartı son başarılı çekimi, hatayı ve uyarıları gösterir. Aynı
  bilgiyi JSON olarak `GET /api/social` verir; `POST /api/social/refresh` hemen çeker.
- "redirect_uri mismatch": paneldeki adres `MINDCRAB_PUBLIC_URL` + `/social/callback/<platform>`
  ile birebir aynı olmalı (http/https, sondaki eğik çizgi dahil).
- YouTube her hafta kopuyorsa uygulama hâlâ *Testing* durumunda.
- Instagram "insights unavailable" uyarısı: hesap profesyonel değil ya da insights izni verilmedi.
- `docker logs mindcrab` içinde `social` ile başlayan satırlar her çekimi anlatır.
