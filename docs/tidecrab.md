# TideCrab: YouTube, Instagram ve TikTok istatistikleri

TideCrab ayrı, isteğe bağlı küçük bir uygulama. Bağladığın hesapların sayılarını resmi
API'lerden düzenli olarak çeker ve MindCrab'deki `Sosyal/` klasörüne akıllı tablo olarak
yazar. Kurmazsan MindCrab hiçbir şey kaybetmez; kurarsan MindCrab'e yalnızca bir bağlantı
anahtarıyla yazar.

| Not | İçinde ne var |
| --- | --- |
| `Sosyal/Videolar.md` | Her video/gönderi bir satır: platform, başlık, tür (Short, Video, Reel, TikTok…), tarih, izlenme, beğeni, yorum, paylaşım, kaydetme, erişim, ortalama izleme, süre, toplam izlenme süresi, izlenme yüzdesi, sonuna kadar izleyen ve atlayan yüzdesi, yeni/kaybedilen takipçi, profil ziyareti, etkileşim, beğenmeme, listeye ekleme, gelir, link |
| `Sosyal/Hesaplar.md` | Hesap başına son durum (takipçi, toplam izlenme/beğeni, içerik sayısı) ve son 28 günün toplamları (izlenme, izlenme süresi, yeni/kaybedilen takipçi, profil ziyareti, erişim, etkileşim, site tıklaması, gelir), grafik |
| `Sosyal/Geçmiş.md` | TideCrab'in her gün kaydettiği anlık durum: takipçi ve izlenmenin zamanla değişimi, grafik |
| `Sosyal/Günlük.md` | Platformun kendi günlük raporu (son 28 gün, 400 gün saklanır): izlenme, izlenme süresi, takipçi, yeni/kaybedilen, profil ziyareti, erişim, beğeni, yorum, paylaşım, gelir |
| `Sosyal/Kitle.md` | Kitle dağılımı: ülke, şehir, yaş/cinsiyet, cihaz, işletim sistemi, abone olan/olmayan |
| `Sosyal/Trafik.md` | İzleyiciler nereden geldi: trafik kaynağı, oynatma yeri, paylaşıldığı yer |
| `Sosyal/İzleyici tutma.md` | En yeni videoların izleyici tutma eğrisi: videonun %10, %20 … %100'ünde kalan izleyici, benzer videolara göre durum (YouTube) |
| `Sosyal/Hikayeler.md` | Instagram hikayeleri: izlenme, erişim, yanıt, paylaşım, ileri/geri dokunma, çıkış (180 gün saklanır) |

Her platform her sütunu vermez; vermediği hücre boş kalır.

Tablolara kendi sütunlarını ekleyebilirsin (ör. "Fikir", "Seri"); TideCrab yalnızca kendi
sütunlarını günceller. Sen aynı anda notu düzenliyorsan TideCrab bunu fark eder (not
özeti değişmişse yazmaz, yeniden okur) ve senin değişikliğini ezmez. Kod `apps/tidecrab`
klasöründe.

## MindCrab'e nasıl bağlanır

TideCrab, MindCrab'in MCP adresine (`/mcp`) MindCrab'de açtığın bir **bağlantı anahtarıyla**
yazar. Bu anahtarı yalnızca `Sosyal` klasörüne sınırla: o zaman TideCrab başka hiçbir notu
okuyamaz ve değiştiremez (denendi: klasör dışına yazma "this connection may not change"
hatasıyla reddedilir, klasör dışındaki notlar ona yokmuş gibi görünür). Anahtarı istediğin
zaman MindCrab'den silip TideCrab'in erişimini kesebilirsin.

1. MindCrab'de **Ayarlar > Bağlantılar**'a git, yeni bağlantı ekle.
2. Adı `TideCrab`, klasörler: `Sosyal`. Salt okunur **yapma** (yazması gerekiyor).
   Bellek profili önemli değil, TideCrab bellek kullanmaz.
3. Çıkan `mcc_...` anahtarını kopyala; yalnızca bir kez gösterilir.
4. Bu anahtarı sunucudaki `.env` dosyasına `TIDECRAB_MINDCRAB_KEY` olarak yaz.

Anahtarı başka bir klasöre sınırlarsan `TIDECRAB_DIR`'i de o klasöre ayarla.

MindCrab kullanmıyorsan TideCrab notları düz bir Markdown klasörüne de yazabilir:
`TIDECRAB_VAULT=/yol/klasor` (anahtar ve adres verme).

## Kurulum (Docker)

1. Her platform için bir geliştirici uygulaması aç ve anahtarlarını al (aşağıdaki bölümler).
2. Anahtarları sunucuda `docker-compose.yml` dosyasının yanındaki `.env` dosyasına yaz.
   `.env` repoda `.gitignore` içinde; hiçbir anahtarı repoya ya da nota koyma.
3. TideCrab'in veri klasörünü aç: `mkdir -p tidecrab && sudo chown 1000:1000 tidecrab`
4. `docker compose --profile stats pull tidecrab && docker compose --profile stats up -d tidecrab`
5. İlk açılışta giriş anahtarı üretilir: `docker compose exec tidecrab crab-app token`
   ile görürsün; `tidecrab/tidecrab_token` dosyasında durur (istersen `.env`'de `TIDECRAB_TOKEN` ver,
   en az 16 karakter).
6. Tarayıcıda TideCrab'i aç, anahtarla giriş yap, her platformda **Bağla**'ya bas ve izin
   ver. Birkaç saniye sonra notlar MindCrab'de dolar.

`.env` örneği (yalnızca kullandığın platformları doldur):

```sh
# MindCrab'de açtığın, Sosyal klasörüyle sınırlı bağlantı anahtarı
TIDECRAB_MINDCRAB_KEY=mcc_...

# TideCrab'in tarayıcıdan açıldığı adres (OAuth dönüş adresi bundan yapılır)
TIDECRAB_PUBLIC_URL=https://istatistik.ornek.com
TIDECRAB_COOKIE_SECURE=true

TIDECRAB_YT_CLIENT_ID=...apps.googleusercontent.com
TIDECRAB_YT_CLIENT_SECRET=...

TIDECRAB_IG_APP_ID=...
TIDECRAB_IG_APP_SECRET=...
# ya da OAuth yerine Meta panelinden aldığın uzun ömürlü token:
# TIDECRAB_IG_TOKEN=...

TIDECRAB_TIKTOK_CLIENT_KEY=...
TIDECRAB_TIKTOK_CLIENT_SECRET=...

# TikTok işletme hesabı (daha çok veri, aşağıdaki "TikTok İşletme" bölümü)
TIDECRAB_TTB_APP_ID=...
TIDECRAB_TTB_SECRET=...
TIDECRAB_TTB_AUTH_URL=https://www.tiktok.com/v2/auth/authorize?...

# Kanal YouTube İş Ortağı Programı'ndaysa gelir de çekilsin
# TIDECRAB_YT_REVENUE=1
```

Compose'daki `tidecrab` hizmeti MindCrab'e Docker ağı içinden `http://mindcrab:3436`
ile ulaşır; MindCrab başka yerdeyse `TIDECRAB_MINDCRAB_URL`'yi değiştir.

Dönüş (redirect) adresleri, her platformun panelinde birebir böyle kayıtlı olmalı:

- `https://ALAN/callback/youtube`
- `https://ALAN/callback/instagram`
- `https://ALAN/callback/tiktok`
- `https://ALAN/callback/tiktok-business`

Platformlar HTTPS ister. Dönüş adresini yalnızca senin tarayıcının açabilmesi yeter, yani
TideCrab'i internete açmak zorunda değilsin: bir ters vekil (Caddy) ya da yalnızca kendi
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

Veri (Data API): abone, toplam izlenme, video başına izlenme/beğeni/yorum, süre, Short mu.

Veri (Analytics API, **YouTube Analytics API** etkinse): video başına izlenme süresi,
ortalama izleme, izlenme yüzdesi, paylaşım, kazanılan/kaybedilen abone, beğenmeme,
listeye ekleme; kanalın günlük raporu ve 28 günlük toplamları; kitle (ülke, yaş/cinsiyet,
cihaz, işletim sistemi, abone olan/olmayan); trafik kaynağı, oynatma yeri, paylaşıldığı
yer; en yeni videoların izleyici tutma eğrisi (`TIDECRAB_RETENTION_VIDEOS`, varsayılan 20).

Gelir: kanal İş Ortağı Programı'ndaysa `.env`'ye `TIDECRAB_YT_REVENUE=1` yaz ve YouTube'u
**yeniden bağla** (gelir için ayrı bir izin istenir). Program dışındaysa YouTube geliri
reddeder; TideCrab bunu bir kez not eder ve gelirsiz devam eder.

## Instagram

Hesabın **Business** ya da **Creator** (profesyonel) olmalı. Kişisel hesap API'ye kapalı.

Meta'da iki giriş yolu var ve TideCrab ikisini de okur; token'ın başından hangisi olduğunu
kendisi anlar, aynı notlara aynı verileri yazar:

- **Instagram Login** (`IGAA...` token): eski uygulamalarda var. Aşağıdaki ilk yol.
- **Facebook Login / Unified login** (`EAA...` token): yeni açılan uygulamalarda yalnızca bu
  var. Panelde "API setup with Instagram login is not available for newer apps" yazıyorsa
  ikinci yolu izle.

### Yol 1: Instagram Login (eski uygulamalar)

1. [Meta for Developers](https://developers.facebook.com/)'ta bir uygulama aç ve
   **Instagram API with Instagram Login** kullanımını ekle.
2. Instagram hesabını uygulamaya ekle (geliştirme modunda tester olarak).
3. Bu üründeki **Instagram app ID** ve **Instagram app secret**'ı `.env`'ye yaz (Facebook
   uygulama kimliği değil). OAuth dönüş adresine `https://ALAN/callback/instagram` yaz.
4. İzinler: `instagram_business_basic`, `instagram_business_manage_insights`.

Kolay yol: aynı panelden hesabın için bir token üretip `TIDECRAB_IG_TOKEN` olarak yazabilirsin;
o zaman **Bağla** adımı gerekmez. Uzun ömürlü token 60 gün geçerli, TideCrab haftada bir
yeniler.

### Yol 2: Facebook Login, sistem kullanıcısı tokenı (yeni uygulamalar)

Bu yolda TideCrab'in **Bağla** düğmesi kullanılmaz: Meta'dan süresiz bir token alıp
`.env`'ye yazarsın, TideCrab onunla `graph.facebook.com` üzerinden okur. Meta'nın panelleri
sık değişir; düğme adları biraz farklı olabilir.

1. Instagram hesabını profesyonel yap ve bir **Facebook sayfasına bağla** (Instagram
   ayarları > Hesap türü ve araçlar, ya da sayfanın ayarlarından "Bağlı hesaplar").
2. [Meta Business Suite](https://business.facebook.com/)'te bir **işletme portföyü**
   (business portfolio) aç ya da varolanı kullan; Facebook sayfasını ve Instagram hesabını
   portföye ekle.
3. [Meta for Developers](https://developers.facebook.com/)'ta **Business** türünde bir
   uygulama aç ve aynı portföye bağla. Instagram kullanım senaryosunu ekle; panel
   "API setup with Facebook login" sunacak.
4. Geliştirme modunda kendi Instagram hesabını **Instagram Tester** olarak ekle ve daveti
   Instagram'dan (Ayarlar > Uygulamalar ve web siteleri > Test davetleri) kabul et.
5. **Facebook Login for Business > Configurations**'ta **Create new configuration** ile bir
   yapılandırma aç (ad: TideCrab). Varlık olarak Instagram hesabını seç. İzinler:
   `instagram_basic`, `instagram_manage_insights`, `pages_show_list`,
   `pages_read_engagement`. Mesaj, yorum ve paylaşım izinlerine gerek yok. Panel dönüş
   adresi isterse `https://ALAN/callback/instagram` yazabilirsin; TideCrab bu yolda onu
   kullanmaz.
6. Business Suite'te **Ayarlar > Kullanıcılar > Sistem kullanıcıları**'ndan bir sistem
   kullanıcısı aç, ona sayfayı, Instagram hesabını ve uygulamayı ata.
7. Sistem kullanıcısında **Generate token** (Token oluştur): uygulamayı seç, süreyi
   **Never** (süresiz) yap, 5. adımdaki izinleri işaretle. Çıkan `EAA...` tokenı
   **yalnızca bir kez** gösterilir.
8. Tokenı `.env`'ye `TIDECRAB_IG_TOKEN=EAA...` olarak yaz ve TideCrab'i yeniden başlat
   (`docker compose --profile stats up -d --no-deps tidecrab`). `.env`'deki token
   değişince TideCrab eskisini bırakıp yenisini kullanır.

TideCrab Instagram hesabını tokenın sayfalarından kendisi bulur. Birden fazla hesap varsa
ya da bulamazsa Instagram hesap kimliğini (17841… ile başlayan sayı) `.env`'ye
`TIDECRAB_IG_USER_ID` olarak yaz. Kimliği Graph API Explorer'da
`me/accounts?fields=instagram_business_account` ile görebilirsin.

Sistem kullanıcısı tokenının süresi dolmaz, TideCrab onu yenilemeye çalışmaz. Bir izin
eksikse TideCrab hangisi olduğunu ve neyin okunamadığını sayfadaki Instagram kartında ve
`docker logs tidecrab`'de yazar (ör. `instagram_manage_insights` yoksa yalnızca profil ve
gönderi sayıları gelir, istatistik gelmez).

Veri: takipçi, takip, gönderi sayısı; gönderi/Reel başına beğeni, yorum ve (izin varsa)
izlenme, erişim, kaydetme, paylaşım, etkileşim, profil ziyareti, takip, ortalama izleme ve
toplam izlenme süresi (Reel); hesabın günlük raporu (erişim, yeni takipçi, takip/takipten
çıkma) ve 28 günlük toplamları (profil ziyareti, site tıklaması, etkileşen hesap);
takipçi ve etkileşen kitle dağılımı (ülke, şehir, yaş/cinsiyet); hikayeler.

- Kitle dağılımını Instagram yalnızca **100'den fazla takipçisi** olan hesaplara verir.
- Hikayeler API'den yalnızca **24 saat** görünür. Hepsini yakalamak için
  `TIDECRAB_INTERVAL`'i 1440 dakikadan küçük tut (varsayılan 360 yeterli). Biten hikayeler
  notta kalır.

## TikTok

1. [TikTok for Developers](https://developers.tiktok.com/)'ta bir uygulama aç.
2. **Login Kit** ve **Display API** ürünlerini ekle. İzinler: `user.info.basic`,
   `user.info.profile`, `user.info.stats`, `video.list`.
3. Web için dönüş adresine `https://ALAN/callback/tiktok` yaz.
4. **Client key** ve **Client secret**'ı `.env`'ye yaz.

TikTok uygulamaları canlıya çıkmadan önce inceleme ister. İnceleme bitene kadar
*Sandbox*'ta kendi hesabını hedef kullanıcı olarak ekleyip deneyebilirsin. Erişim tokenı
24 saat, yenileme tokenı 1 yıl geçerli; TideCrab ikisini de kendisi yeniler.

Veri: takipçi, takip, toplam beğeni, video sayısı; video başına izlenme, beğeni, yorum,
paylaşım ve süre.

## TikTok İşletme (Business Accounts API)

TikTok'un herkese açık API'si (yukarıdaki bölüm) yalnızca toplam sayıları verir.
İşletme/creator hesabın varsa TikTok **Accounts API** çok daha fazlasını açar: hesabın
günlük izlenme, profil ziyareti, takipçi, beğeni/yorum/paylaşım; kitle (ülke, yaş,
cinsiyet); video başına erişim, toplam ve ortalama izlenme süresi, sonuna kadar izleme
yüzdesi, yeni takipçi, trafik kaynağı ve izleyici dağılımı. İkisini birlikte ayarlarsan
TideCrab işletme modülünü kullanır, o başarısız olursa herkese açık API'ye düşer.

Bu modül TikTok'un herkese açık belgelerinin bir kısmına göre yazıldı ve **gerçek API'ye
karşı denenmedi** (sahte bir API ile denendi). İlk bağlamada bir alan reddedilirse TideCrab
daha az alanla yeniden dener ve bunu sayfadaki platform kartında uyarı olarak gösterir.

1. TikTok hesabını uygulamadan **İşletme hesabı**na çevir (Ayarlar > Hesap).
2. [TikTok for Business geliştirici portalı](https://business-api.tiktok.com/portal)'nda
   geliştirici hesabı aç ve bir uygulama oluştur. Uygulamaya bir logo ekle.
3. İzin olarak **TikTok Accounts**'u seç; kapsamlar: `user.info.basic`, `user.insights`,
   `video.list`, `video.insights`.
4. Dönüş adresine `https://ALAN/callback/tiktok-business` yaz.
5. 20 Mart 2026'dan beri Accounts API için ayrıca **Accounts API Access Application Form**
   doldurman gerekiyor. Onay gelene kadar bağlantı reddedilir.
6. Onaydan sonra **My Apps > App Detail**'den uygulama kimliğini (App ID), gizli anahtarı
   (Secret) ve **yetkilendirme adresini** kopyala; `.env`'ye `TIDECRAB_TTB_APP_ID`,
   `TIDECRAB_TTB_SECRET` ve `TIDECRAB_TTB_AUTH_URL` olarak yaz. TideCrab adresteki
   `state` ve `redirect_uri`'yi kendisi değiştirir.
7. TideCrab sayfasında **TikTok İşletme** kartında **Bağla**'ya bas. TikTok'un verdiği
   onay kodu 10 dakika geçerli, bu yüzden izin ekranında bekleme.

## API'lerin vermediği şeyler

TideCrab yalnızca resmi API'lerin verdiği sayıları çekebilir. Studio uygulamalarında olup
API'de olmayanlar:

- YouTube: gösterim (impression) ve gösterim tıklama oranı (CTR), canlı (gerçek zamanlı)
  sayılar, "izleyicilerin izlediği diğer kanallar". Analytics verisi
  1-2 gün gecikmeli gelir.
- Instagram: 24 saati geçmiş hikayeler (TideCrab o zamana kadar çektiyse notta durur),
  100'den az takipçili hesapta kitle dağılımı.
- TikTok herkese açık API: toplam izlenme süresi, kitle, trafik kaynağı (bunlar yalnızca
  işletme modülünde).

## Ayarlar

| Değişken | Varsayılan | Ne işe yarar |
| --- | --- | --- |
| `TIDECRAB_MINDCRAB_URL` | | MindCrab adresi, ör. `http://mindcrab:3436` |
| `TIDECRAB_MINDCRAB_KEY` | | MindCrab bağlantı anahtarı (`mcc_...`) |
| `TIDECRAB_VAULT` | | MindCrab yerine notların yazılacağı düz klasör |
| `TIDECRAB_DATA` | `./data` | Platform tokenları ve giriş anahtarı burada durur |
| `TIDECRAB_TOKEN` | üretilir | Sayfanın giriş anahtarı (en az 16 karakter) |
| `TIDECRAB_PORT` / `TIDECRAB_HOST` | `3441` / `0.0.0.0` | Dinlenen adres |
| `TIDECRAB_COOKIE_SECURE` | `false` | HTTPS arkasındaysa `true` |
| `TIDECRAB_PUBLIC_URL` | istek adresi | OAuth dönüş adresinin başı |
| `TIDECRAB_INTERVAL` | `360` | Kaç dakikada bir çekilsin (en az 15) |
| `TIDECRAB_IG_TOKEN` | | Elle üretilmiş Instagram tokenı (`IGAA...` ya da `EAA...`); değişince yenisi kullanılır |
| `TIDECRAB_IG_USER_ID` | bulunur | `EAA...` tokenla okunacak Instagram hesabının kimliği |
| `TIDECRAB_MAX_ITEMS` | `200` | Platform başına en yeni kaç içerik (en çok 1000) |
| `TIDECRAB_RETENTION_VIDEOS` | `20` | İzleyici tutma eğrisi çekilecek en yeni video sayısı (en çok 200) |
| `TIDECRAB_YT_REVENUE` | | `1`: YouTube gelirini de iste (İş Ortağı Programı gerekir) |
| `TIDECRAB_TTB_APP_ID` / `TIDECRAB_TTB_SECRET` | | TikTok İşletme uygulamasının kimliği ve gizli anahtarı |
| `TIDECRAB_TTB_AUTH_URL` | | Portaldan kopyalanan yetkilendirme adresi |
| `TIDECRAB_DIR` | `Sosyal` | Notların yazılacağı klasör |

Hiçbir platformun anahtarı yoksa yalnızca sayfa açılır, hiçbir şey çekilmez.
`tidecrab fetch` bir kez çekip çıkar (ör. cron için).

## Güvenlik

- Uygulama anahtarları ve MindCrab anahtarı yalnızca ortam değişkenlerinden okunur.
- MindCrab anahtarı tek klasörle sınırlı olduğu için TideCrab ele geçse bile yalnızca
  `Sosyal/` notlarına dokunabilir. Anahtarı MindCrab'den silmek erişimi hemen keser.
- Hesap tokenları `TIDECRAB_DATA/social_tokens.json` dosyasında, yalnızca sahibinin
  okuyabildiği izinle (0600) durur; notlara yazılmaz. Bağlantıyı kesmek için sayfadaki
  **Bağlantıyı kes** düğmesi tokenı siler.
- TideCrab platformlardan yalnızca okuma izni ister: paylaşım yapamaz, yorum yazamaz.
- Hata mesajları sayfaya ve günlüğe yazılmadan önce içlerindeki token benzeri uzun
  değerler silinir.
- Sayfa giriş ister (çerez HttpOnly, SameSite=Strict; yanlış denemeler yavaşlatılır).
  Dönüş adresi herkese açıktır ama yalnızca TideCrab'in 15 dakika içinde verdiği tek
  seferlik `state` ile çalışır.

## Bellek

1 GB RAM'li sunucu için tasarlandı: çekim tek, küçük (512 KB yığın) bir arka plan iş
parçacığında çalışır; sayfalar tek tek okunur ve hemen tabloya işlenir, büyük JSON
bellekte tutulmaz. Compose'da kap `mem_limit: 64m` ile sınırlı. Ölçüm (yayın derlemesi,
sahte API'lerle, en yüksek RSS):

| Durum | Bellek (RSS) |
| --- | --- |
| TideCrab boşta | 3-7 MB |
| Dört platform, platform başına 200 içerik, MindCrab'e anahtarla yazarken | 11-16 MB |
| En kötü durum: platform başına 1000 içerik, uzun açıklamalar, 200 tutma eğrisi | 26-35 MB |

MindCrab'in kendisi bundan etkilenmez; istatistik kodu MindCrab'in içinde değil.

## Sorun giderme

- Sayfadaki her platform kartı son başarılı çekimi, hatayı ve uyarıları gösterir. Aynı
  bilgiyi JSON olarak `GET /api/status` verir (`Authorization: Bearer <giriş anahtarı>`);
  `POST /refresh` hemen çeker.
- "MindCrab refused the key": anahtar silinmiş ya da yanlış kopyalanmış.
- "this connection may not change ...": anahtarın klasörü `TIDECRAB_DIR` ile aynı değil.
- "redirect_uri mismatch": paneldeki adres `TIDECRAB_PUBLIC_URL` + `/callback/<platform>`
  ile birebir aynı olmalı (http/https, sondaki eğik çizgi dahil).
- YouTube her hafta kopuyorsa uygulama hâlâ *Testing* durumunda.
- Instagram "insights unavailable" uyarısı: hesap profesyonel değil ya da insights izni verilmedi.
- Instagram "the token lacks the … permission": sistem kullanıcısı tokenını o izin
  işaretli olarak yeniden üret, `.env`'yi güncelle, TideCrab'i yeniden başlat.
- Instagram "no Instagram professional account is linked": Instagram hesabı bir Facebook
  sayfasına bağlı değil ya da sayfa sistem kullanıcısına atanmadı; `TIDECRAB_IG_USER_ID`
  vermek de çözer.
- "revenue skipped": kanal İş Ortağı Programı'nda değil ya da gelir izni için YouTube
  yeniden bağlanmadı.
- TikTok İşletme 401/403: Accounts API başvurusu henüz onaylanmadı ya da kapsamlar eksik.
- `docker logs tidecrab` her çekimi anlatır.
