<div align="center">

<a href="https://lattice-writer.github.io/lattice/">
  <img src="./src-tauri/icons/app-icon.svg" alt="Lattice" width="80" />
</a>

<h1>Lattice</h1>

macOS için yerel öncelikli, yerel LaTeX ve Typst çalışma alanı; makaleleriniz, ortak yazarlarınız ve bir yapay zeka ajanı aynı pencerede

[İndir](https://github.com/lattice-writer/lattice/releases/latest)&emsp;[Tarayıcıda deneyin](https://lattice-writer.github.io/lattice/demo/)&emsp;[Kullanım kılavuzu](https://lattice-writer.github.io/lattice/guide/)&emsp;[Web sitesi](https://lattice-writer.github.io/lattice/)&emsp;[Filmi izleyin](https://lattice-writer.github.io/lattice/#film)&emsp;[Sürüm notları](https://github.com/lattice-writer/lattice/releases)&emsp;[Geliştirici belgeleri](docs/README.md)&emsp;[Sorunlar](https://github.com/lattice-writer/lattice/issues)&emsp;[English](README.md)&emsp;[中文](README.zh-CN.md)

[![Release](https://img.shields.io/github/v/release/lattice-writer/lattice?style=flat-square&label=release&color=556324)](https://github.com/lattice-writer/lattice/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/lattice-writer/lattice/ci.yml?branch=main&style=flat-square&label=checks)](https://github.com/lattice-writer/lattice/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0%20%2F%20GPL--3.0-556324?style=flat-square)](#lisans)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.webp" />
    <img src="docs/images/hero-light.webp" alt="Bir LaTeX makalesi açıkken Lattice: solda Project tree ve Papers kütüphanesi, ortada main.tex kaynak kodu, sağda derlenmiş PDF" width="900" />
  </picture>
</p>

## Neden Lattice

Bir makale tek bir `.tex` dosyasından ibaret değildir: kontrol ettiğiniz PDF, atıf yaptığınız makaleler, ortak yazarlarınızın bıraktığı yorumlar, sonuçlarınızın arkasındaki kod ile şekiller ve sizinle birlikte düzenleme yapan bir ajandır.
Lattice bunların hepsini GPUI ve Zed düzenleyicisi üzerine kurulu tek bir yerel Mac uygulamasında bir arada tutar.
Projeniz diskte sıradan bir klasör olarak kalır; böylece çevrimdışı çalışır, başka herhangi bir düzenleyicide açılır ve Git ile uyumludur; Overleaf makalenizin yaşadığı yer değil, yalnızca bir eşitleme hedefidir.

## Yazın

Yazarken tamamlama ve tanılama, çift yönlü SyncTeX atlamaları ve kendi TeX Live kurulumunuzla tek tıkla derleme ile kaynak kod ve PDF yan yana durur (veya ikinci bir ekran için PDF ayrı bir pencerede açılır).
LuaLaTeX projelerinde **LuaLaTeX canlı önizleme**, tam TeX derlemesini beklemeden yazdığınız paragrafı `rtex` aracılığıyla anlar içinde PDF üzerine çizer.
Bir `.tex` sekmesini **Source** görünümünden **Visual** görünümüne geçirerek başlıkları, vurguları, denklemleri, listeleri ve şekilleri aynı düzenleyici içinde yerinde çizilmiş hâliyle okuyup düzenleyin.
Lattice ayrıca tek seferlik yaklaşık 22 MB'lık Typst desteği indirerek ve hiç TeX kurulumu gerektirmeden, yazarken derlenen canlı önizleme, tanılama ve Typst Universe paketleriyle [Typst](docs/guide/typst.md) (`.typ`) belgeleri yazıp derler.

Bir anahat şeridi bölümlerinizi takip eder, `\cite` anahtarları üzerine gelindiğinde referansını gösterir ve anlamları tanımlı altı vurgulayıcı hâlâ üzerinde çalışılması gereken yerleri işaretler.
NeurIPS, ICML, ICLR, ACL, CVPR (rebuttal dâhil), AAAI, IEEE, ACM, Tsinghua ya da USTC tez veya Blank Typst şablonuyla yeni bir proje başlatın; ya da analiz betikleriniz, verileriniz ve makaleleriniz aynı çalışma alanını ve Ajan bağlamını paylaşsın diye mevcut bir kod deposunun içine **New manuscript from template…** ile makale ekleyin.
**Export for arXiv** kendi başına derlenen tek bir ZIP oluşturur.
Yerleşik **Terminal** panelini (`⌃\``) açarak proje klasöründe oturum kabuğunuzu çalıştırın, kaydırma geçmişinde arama yapın veya kod dosyalarını `⌘R` ile çalıştırın.
Herhangi bir paneli istediğiniz yere sabitleyin, Yazma, Okuma ve Kaynakça düzenleri arasında geçiş yapın veya kendi çalışma alanlarınızı kaydedin.
Takip ettiğiniz web bağlantıları varsayılan tarayıcınızda ya da editörün ve PDF'in yanına sabitlenmiş **Browser** panelinde açılır; bu panel kendi oturum açma bilgilerini saklar (Settings › Editor & builds › Open links in).

## Gözden Geçirin

<img src="docs/images/review.webp" alt="2. turda üç öneri içeren Annotations paneli; ajanın özetin açılış cümlesini yeniden yazımı main.tex içinde Accept, Reject ve Try again seçenekleriyle satır içi açık" width="900" />

Her düzenleme için bir gerekçeyle birlikte yerinde **Proofread** (Yazım Denetimi) veya **Polish** (İyileştirme) yapmak üzere metin seçin.
Kaynak koda veya PDF'e notlar ekleyin, ardından notlarınızdan turlar hâlinde düzeltme yapın: ajan her biri için bir düzenleme önerir ve siz bunu yerinde kabul eder veya reddedersiniz.
Notlar ve Overleaf yorumları PDF'in yanındaki bir sütunda da hizalanır; her biri sayfadaki işaretiyle aynı hizada gösterilir ve bunları orada okuyabilir, yanıtlayabilir ve çözümleyebilirsiniz.
**Export review PDF**, işaretlediğiniz notları derlenmiş PDF'in bir kopyasına standart PDF yorumları olarak yazar; böylece iş birliği yaptığınız kişiler bunları Önizleme, Acrobat veya Zotero'da okuyabilir.

### Kendi ajanınızı getirin

Agent paneli [Claude Code](https://github.com/anthropics/claude-code) veya [Codex](https://github.com/openai/codex) ya da Mac'inizde kendi hesabınızla oturum açılmış Cursor, Antigravity (`agy`), OpenCode veya Droid gibi başka bir ajan CLI'ını çalıştırır.
Ya da Settings › Agent › Model endpoint bölümünden kendi OpenAI veya Anthropic uyumlu API'nizi bağlayın: bir adres, (Anahtar Zincirinizde saklanan) bir anahtar ve model adları; ajan bunu herhangi bir komut satırı aracı kurmaya gerek kalmadan Pi üzerinden çalıştırır.
Lattice kendi içinde bir model veya yapay zeka aboneliğiyle gelmez.
Ajan projenizi ve makalelerinizi okur, derleme hatalarını düzeltir ve dosyaları düzenler; her değişiklik inceleyebileceğiniz veya geri alabileceğiniz bir diff olarak gösterilir.
Ayrıca Zotero veya Heptabase gibi bu CLI'a eklediğiniz MCP sunucularını da kullanabilir: bkz. [Zotero, Heptabase ve Agent paneli](docs/zotero-and-notes.md).
Ters yönde, Settings › Agent › MCP bölümünde tek bir tıklama Mac, Windows veya Linux bilgisayarınızdaki herhangi bir harici ajanı (örneğin Claude Code, Codex veya Cursor) MCP üzerinden Lattice'in kendi araçlarına bağlar (Windows ve Linux'ta bu araçlardan 14'ü sunulur): bkz. [Lattice araçlarıyla bir CLI](docs/guide/agent-cli.md).

## Araştırın

<img src="docs/images/papers.webp" alt="Solda Papers kütüphanesi, ortada okunabilir bir sayfa olarak açık Attention Is All You Need makalesi ve sağda derlenmiş taslak PDF" width="900" />

arXiv kimliği, DOI, başlık, bağlantı, BibTeX veya yerel PDF ile ya da doğrudan Zotero kütüphanenizden makale ekleyin; her birini taslağınızın yanında bir blog yazısı, makale veya PDF olarak okuyun.
Üzerine gelindiğinde referansı görerek tek adımda atıf yapın.
Kütüphane atıf yaptıklarınıza göre sıralar, filtreler ve gruplar.
**Check references**, kaynakçanızdaki tüm veya seçili girdileri yayımlanmış kayıtlarıyla karşılaştırır (önce Semantic Scholar, yanıtlayamadıkları için diğer kaynaklar), bulguları gereken işleme göre gruplar (To fix, To review, Incomplete, Not checked, Kept, Verified), düzeltmeleri tek tek veya **Apply all** ile uygular ve raporu çalıştırmalar arasında saklar.

## Overleaf ile İş Birliği Yapın

<img src="docs/images/collab.webp" alt="Overleaf yorum vurguları ve bir ortak yazarın canlı imleciyle main.tex; yanında Overleaf panelinin Comments sekmesi" width="900" />

Canlı çevrimiçi durum, sohbet, yorumlar ve izlenen değişikliklerle çift yönlü Overleaf eşitlemesi.
Ortak yazarlarınız Overleaf'te kalır ve düzenlemeleri yazdıkları anda gelir; başka kimsenin Lattice kullanması gerekmez.
Yorumlar kişi başına tek bir renkle konuşma düzeninde okunur ve kenar boşluğu incelemesi yorumlar ile önerileri ilgili satırların yanına yerleştirir.

## Her Format

<img src="docs/images/formats.webp" alt="notes.md biçimlendirilmiş bir Markdown belgesi olarak açık, yanında derlenmiş PDF; Project tree aynı projenin .excalidraw beyaz tahtasını, HTML sayfasını, elektronik tablosunu ve slaytlarını listeler" width="900" />

Bloklar hâlinde düzenlenen Markdown notları, Excalidraw beyaz tahtaları (`.excalidraw`), etkileşimli HTML sayfaları ve formüllü elektronik tablolar makaleyle aynı projede yer alır.
Slaytlar [Open Slide](https://github.com/open-slide/open-slide) altyapısını kullanan React sunumlarıdır: bunları düzenleyin, üzerlerine yorum yapın, ajanın revize etmesini sağlayın ve Lattice içinden sunum yapın.
**Import files…** Mac'inizdeki diğer her şeyi içeri aktarır.

## Geçmiş

<img src="docs/images/history.webp" alt="History paneli: ajanın main.tex düzenlemesi Restore this file seçeneğiyle diff'ine genişletilmiş; yanında daha önceki düzenlemeler ve sağda derlenmiş PDF" width="900" />

Kaydedilen sürümler, sizin veya ajanın yaptığı her düzenleme ve Overleaf geçmişi için tek bir zaman çizelgesi.
Herhangi bir kaydı açarak diff'ini görün ve bir dosyayı geri yükleyin ya da herhangi iki sürümü **Compare…** ile karşılaştırıp değişikliklerin işaretlendiği PDF'i (TeX Live'ınızdaki `latexdiff` aracılığıyla) dışa aktarın.
**Track changes** inceleme modunu açar: o andan itibaren yaptığınız düzenlemeler siz yazarken kaynak kodda işaretlenir, PDF de bunları işaretli olarak gösterebilir ve bir Overleaf planına gerek kalmadan her değişikliği tek tek veya tümünü birden kabul edip reddedebilirsiniz.
Proje bir depo olduğunda Git paneli değişiklikleri ve pull request'leri gösterir.

## Kurulum

Lattice'in yerel Mac uygulaması Apple silicon veya Intel işlemcili macOS 14 ve üzeri Mac'lerde çalışır ve LaTeX'i kendi [MacTeX](https://tug.org/mactex/) veya TeX Live kurulumunuzla derler (Typst için TeX gerekmez).
Henüz TeX kurulu değil mi? Lattice sizin için BasicTeX kurmayı teklif eder: bu Get started kontrol listesinin ilk adımıdır ve TeX bulamayan bir derleme de bunu önerir.

1. [Son sürümden](https://github.com/lattice-writer/lattice/releases/latest) `.dmg` dosyasını indirin ve Lattice'i Uygulamalar klasörüne sürükleyin: Apple silicon için `Lattice-native_<version>_aarch64.dmg`, Intel Mac'ler için `Lattice-native_<version>_x64.dmg` (Apple menüsü → Bu Mac Hakkında penceresi Apple silicon'da **Çip**, Intel'de **İşlemci** gösterir).
   Veya Homebrew ile kurun: `brew install --cask lattice`.
   Uygulama kendini günceller, bu nedenle Homebrew yükseltmeleri uygulamaya bırakır.
2. Bir klasör açın, bir şablondan başlayın veya bir Overleaf projesi bağlayın.
   Proje menüsündeki **Guided tutorial**, Get started listesinin (PDF derlemekten ajanın bir paragrafı revize etmesine izin vermeye kadar altı adımlı kontrol listesi) yanında örnek bir makale açar.

Resmi Mac derlemeleri imzalıdır, Apple tarafından onaylanmıştır (notarized) ve kendilerini günceller.

**Linux (deneysel, klasik uygulama).** Linux derlemeleri klasik Tauri uygulamasını çalıştırır.
Linux kontrollerinden geçen sürümler, Ubuntu 22.04 veya üzeri, Fedora 45 ve benzeri dağıtımlar için x86_64 `.AppImage` (`Lattice_*.AppImage`) dosyası içerir.
Çalıştırılabilir yapın (`chmod +x Lattice_*.AppImage`) ve çalıştırın; dağıtımınızın paketlerindeki TeX Live ile derler.
Linux'ta Lattice yeni sürümleri kontrol eder ve GitHub Releases'a bağlantı verir ancak kendini güncellemez; her yeni sürümü kendiniz indirmelisiniz.
Yerleşik Ajan, dağıtımınızdan `bubblewrap` ve FUSE (`fuse3`), bubblewrap'in korumalı alan başlatmasına izin veren bir sistem (ayrıcalıksız kullanıcı ad alanları) ve Linux 6.12 veya üzeri gerektirir; bunlardan biri eksikse Ajan korumalı alan olmadan çalışır; paneli neyin eksik olduğunu ve kurmak ya da değiştirmek gerekenleri (Ubuntu 24.04'te AppArmor ayarı `kernel.apparmor_restrict_unprivileged_userns` dahil) bildirir ve her turun sonunda `.bib` dosyalarına yapılan değişiklikleri geri alıp tutmanıza ya da atmanıza bırakır.
Daha eski bir çekirdekte bir ayar, azaltılmış yalıtımla yine de çalıştırır (Settings › Agent › Environment).

**Windows (deneysel, klasik uygulama).** Windows derlemeleri klasik Tauri uygulamasını çalıştırır.
Windows kontrollerinden geçen sürümler, SHA-256 sağlama toplamı ve kurulum talimatlarıyla birlikte imzasız x64 `windows-x64-experimental-setup.exe` dosyasını içerir.
SmartScreen bilinmeyen yayıncı hakkında uyarı verebilir.
Yerleşik Ajan Windows'ta korumalı alan olmadan çalışır: Claude Code ya da Codex kuruluysa veya Ayarlar'dan bir model uç noktası verilmişse kullanılabilir; Lattice, `.bib` dosyalarında yaptığı doğrudan değişiklikleri her turun sonunda geri alır ve saklamadan önce size sorar. Otomatik güncellemeler kullanılamaz; Lattice kurulum iletişim kutusundan sizin için TeX Live kurabilir veya kendiniz kurabilirsiniz.
Gereksinimler ve sınırlamalar için [Windows kılavuzuna](docs/windows.md) bakın.

## Katkıda Bulunma

Kaynaktan derlemek için [CONTRIBUTING.md](CONTRIBUTING.md), yerel Mac uygulaması için [gpui/README.md](gpui/README.md) ve [geliştirici belgelerine](docs/README.md) bakın.
Hata bildirimleri ve pull request'ler memnuniyetle karşılanır; büyük bir yeniden düzenlemeden önce lütfen bir [sorun kaydı](https://github.com/lattice-writer/lattice/issues) açın.

## Teşekkürler

Lattice birçok açık kaynak projenin üzerinde yükselmektedir.
Başlıcaları:

- [Zed](https://github.com/zed-industries/zed) — düzenleyici, arama, Vim modu ve terminal crate'leri yerel Mac uygulamasına güç verir.
- [GPUI](https://www.gpui.rs/) ([gpui-fast](https://github.com/longbridge/gpui-fast) ve GPUI Kit ile birlikte) — yerel Mac uygulamasının arkasındaki GPU hızlandırmalı arayüz çatısı.
- [PDFium](https://pdfium.googlesource.com/pdfium/) — yerel Mac uygulamasındaki PDF işleme motoru.
- [Typst](https://github.com/typst/typst) — `.typ` belgeleri için dizgi sistemi.
- [Univer](https://github.com/dream-num/univer) — elektronik tablo motoru.
- [Open Knowledge](https://github.com/inkeep/open-knowledge) (`inkeep/open-knowledge`) — Inkeep tarafından geliştirilen ve Lattice'in önceki görsel Markdown düzenleyicisinin özgün temelini oluşturan proje.
  Lattice o zamandan beri kendi motoruna geçti ancak düzenleyici oradan başladı ve kendilerine minnettarız.
- [Trellis](https://github.com/DanFessler/trellis) — Dan Fessler tarafından geliştirilen, Lattice çalışma alanının sabitlenebilir panel düzeni.
  Uses Trellis by DanFessler - github.com/DanFessler/trellis.
- [Synara](https://github.com/Emanuele-web04/synara) — T3 Tools Inc. ve Emanuele Di Pietro tarafından geliştirilen, Lattice'in yapay zeka asistanının arkasındaki ajan çalışma zamanı.
- [Open Slide](https://github.com/open-slide/open-slide) — sunumlara güç veren proje.
- [Excalidraw](https://github.com/excalidraw/excalidraw) — beyaz tahta.
- [Tiptap](https://github.com/ueberdosis/tiptap) ve [CodeMirror](https://codemirror.net/) — görsel Markdown düzenleyici ve klasik uygulamanın kaynak kod düzenleyicisi.
- [PDF.js](https://github.com/mozilla/pdf.js) — klasik uygulamadaki PDF görüntüleyici.
- [Tauri](https://github.com/tauri-apps/tauri) — klasik Windows ve Linux derlemelerinin masaüstü kabuğu.

## Lisans

Depodaki `gpui/` dışındaki kısım (paylaşılan `lattice-core` arka ucu ve klasik Tauri uygulaması dâhil) [Apache License 2.0](LICENSE) altında lisanslanmıştır (ayrıca bkz. [NOTICE](NOTICE)); T3 Tools Inc. ve Emanuele Di Pietro tarafından geliştirilen MIT lisanslı [Synara](https://github.com/Emanuele-web04/synara) ajan çalışma zamanını içerir.
0.1.341 dahil ve öncesi sürümler GPL-3.0-or-later lisanslıydı ve bu koşullar altında kullanılabilir olmaya devam etmektedir.
Bileşen lisansları için [üçüncü taraf bildirimlerine](THIRD_PARTY_NOTICES.md) ve çalışma zamanı ayrıntıları için [Synara entegrasyon notlarına](docs/synara-runtime.md) bakın.

[`gpui/`](gpui/) içindeki yerel Mac uygulaması, Zed'in GPL-3.0-or-later crate'lerini bağladığı için **GPL-3.0-or-later** ([`gpui/LICENSE`](gpui/LICENSE)) altında lisanslanmıştır; [`gpui/README.md`](gpui/README.md#license) dosyasında listelendiği gibi `gpui/compat/` ve `gpui/patches/` Apache-2.0 olarak kalır.
`gpui/` dışındaki her şey Apache-2.0 olarak kalır.

Çalışma alanının sabitlenebilir panel düzeni Trellis (klasik uygulamada `@danfessler/trellis` ve `@danfessler/trellis-react`, yerel uygulamada ise [`gpui/crates/trellis/`](gpui/crates/trellis/README.md) içindeki Rust/GPUI portu), ticari veya kâr amacı güden kullanım için ayrı bir ticari katmana sahip **Trellis Public License v1.0 (Non-Commercial)** altındadır: bkz. [`public/licenses/trellis-LICENSE.md`](public/licenses/trellis-LICENSE.md), [`public/licenses/trellis-LICENSE-NONCOMMERCIAL.md`](public/licenses/trellis-LICENSE-NONCOMMERCIAL.md), [`public/licenses/trellis-LICENSE-COMMERCIAL.md`](public/licenses/trellis-LICENSE-COMMERCIAL.md) ve `gpui/crates/trellis/` içindeki ilgili dosyalar.
Birleşik yerel uygulamanın tüm lisans olguları için [`gpui/README.md`](gpui/README.md#trellis-and-the-gpui-app) dosyasına bakın.
Uses Trellis by DanFessler - github.com/DanFessler/trellis.

> Hukuki ve lisans koşullarında İngilizce [README](README.md) ve depo içindeki `LICENSE` dosyaları esas alınır.
