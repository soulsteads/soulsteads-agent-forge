# Soulsteads Agent Forge

🌐 [English](README.md) · [简体中文](README.zh-CN.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Bahasa Indonesia](README.id.md) · [Русский](README.ru.md) · [Français](README.fr.md)

[README berbahasa Inggris](README.md) adalah rujukan resmi; terjemahan ini mungkin belum memuat pembaruan terbaru.

<!-- English source: README.md at f10fad150aef1a01b49a3ae4dde4721b686d5b33 (blob 9c6534ae6c0ec835234356f40d1a73589100311f). -->

![Logo produk Agent Forge](assets/masthead.svg)

<p align="center">
  <strong>Jadikan pekerjaan agen yang berulang sebagai alur kerja yang dapat dijalankan kembali. Lihat hasil setiap eksekusi.</strong>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="Lisensi: Apache 2.0" /></a>
  <a href="docs/support.md#requirements"><img src="https://img.shields.io/badge/Rust-1.97%2B-informational?logo=rust" alt="Memerlukan Rust 1.97 atau lebih baru" /></a>
  <a href="docs/support.md#tested-preview-path"><img src="https://img.shields.io/badge/status-early%20preview-yellow" alt="Status: pratinjau awal" /></a>
</p>

<p align="center">
  <a href="#quick-start">Mulai cepat</a> ·
  <a href="docs/flows.md">Panduan alur kerja</a> ·
  <a href="docs/operations.md">Operasi</a> ·
  <a href="docs/recovery.md">Pencadangan dan pemulihan</a> ·
  <a href="docs/guide.md">Semua panduan</a>
</p>

Forge adalah otomasi alur kerja open source yang dihosting sendiri. Definisikan langkah tugas berulang sekali, jalankan sesuai permintaan atau jadwal, dan periksa catatan setiap eksekusi. Saat suatu langkah gagal atau hasil tindakan eksternal belum pasti, Anda memiliki catatan untuk diteliti alih-alih memulai kembali tanpa arah.

[![Tampilan Runs Agent Forge yang menunjukkan dua langkah contoh selesai dan laporan akhirnya](docs/images/forge-run-steps.png)](docs/images/forge-run-steps.png)

*Contoh eksekusi dua langkah yang selesai, diambil pada Forge v0.3.0. [Coba demo opsional ini](docs/first-workflow.md#run-the-optional-example-with-bash) menggunakan basis data PostgreSQL terpisah dan kosong.*

**Contohnya:** [Contoh tinjauan PR Rust](examples/rust-pr-review/README.md) mencatat identitas patch, temuan tinjauan, dan pemeriksaan kutipannya. Seorang manusia menentukan tindak lanjut laporan tersebut: contoh ini tidak menyetujui atau menggabungkan PR.

<a id="why-agent-forge"></a>

## Mengapa Agent Forge?

Gunakan [Agent Workboard](https://github.com/soulsteads/soulsteads-agent-workboard) untuk menugaskan pekerjaan, melihat penanggung jawabnya, dan meninjau hasil yang diajukan. Gunakan Forge untuk menjalankan langkah proses berulang dan mencatat hasilnya.

- **Definisikan pekerjaan sekali saja.** Tulis alur kerja dengan langkah dan masukan yang eksplisit. Jalankan sesuai kebutuhan atau jadwal dalam zona waktu pilihan Anda.
- **Periksa hasilnya.** Ikuti pemicu terjadwal hingga eksekusinya, baca keluaran setiap langkah, dan lihat kegagalan atau dampak tak pasti yang membutuhkan perhatian.
- **Operasikan dari antarmuka pilihan Anda.** Gunakan dasbor web lokal atau CLI, atau integrasikan melalui API HTTP terautentikasi, stdio MCP, atau Streamable HTTP MCP opsional. Semuanya menggunakan izin aktor yang sama.

<a id="what-you-can-do"></a>

### Apa yang bisa dilakukan

**Dapatkan laporan kesiapan rilis setiap pagi.** Definisikan pemeriksaan untuk proyek Anda, tentukan jadwal, dan buka setiap eksekusi untuk melihat laporan serta langkah-langkah di baliknya.

**Tinjau patch Rust dengan proses yang dapat diulang.** Gunakan agen yang dikonfigurasi untuk menghasilkan temuan terkait baris yang diubah, simpan bersama eksekusinya, dan periksa batasan tinjauan sebelum bertindak.

**Cari tahu apa yang terhenti, bukan memulai ulang tanpa informasi.** Jika pekerjaan terganggu, periksa langkah yang telah selesai terlebih dahulu. Jika mungkin ada perubahan pada layanan eksternal, periksa layanan tersebut sebelum mencoba kembali. Forge dapat memperlihatkan kapan hasil menjadi tidak pasti; Forge tidak dapat membatalkan perubahan itu.

**Pratinjau awal.** Forge menyimpan riwayat alur kerja dalam home lokal yang persisten
dan basis data PostgreSQL khusus. Dasbornya hanya mendengarkan pada localhost.

<a id="quick-start"></a>

## Mulai cepat

Pasang CLI yang sudah dipublikasikan tanpa mengkloning atau membangun Forge:

```bash
curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash
```

Lanjutkan hanya setelah penginstal menampilkan `Installed forge` dan tag rilis stabil yang dipilih. Pastikan biner yang terpasang melaporkan versi tersebut, lalu tambahkan ke PATH terminal ini:

```bash
"$HOME/.soulsteads/bin/soulsteads-forge" --version
export PATH="$HOME/.soulsteads/bin:$PATH"
```

Kemudian [inisialisasi dan mulai ruang kerja Anda sendiri](docs/install.md#2-set-up-your-home-and-start-forge).
Anda membutuhkan basis data PostgreSQL khusus Forge. Penyiapan memberikan token operator privat untuk dasbor. Mulai ulang dengan home
dan basis data yang sama untuk mempertahankan pekerjaan dan riwayat eksekusi.

Penyiapan tidak mengimpor atau menjalankan contoh, dan produk Soulsteads lain
maupun akun model tidak diperlukan untuk memulai Forge.

<a name="1-install-and-start-forge"></a><a name="2-run-a-two-step-workflow"></a><a name="3-put-it-on-a-schedule"></a>
<a name="start-with-one-bash-script"></a><a name="manual-setup-from-source"></a>
[Pasang dan login](docs/install.md) · [Daftarkan layanan pengguna](docs/install.md#install-a-user-service-on-linux) · [Tulis alur kerja](docs/flows.md)

<a name="how-forge-works"></a>
[Rincian eksekusi dan pemulihan](docs/first-workflow.md#how-forge-works)

<a id="documentation"></a>

## Dokumentasi

| Saya ingin… | Mulai di sini |
| --- | --- |
| Memahami eksekusi, state, dan batas ekstensi Forge | [Arsitektur](docs/ARCHITECTURE.md) |
| Menulis alur kerja, mengirim parameter, atau memeriksa hasil | [Panduan alur kerja](docs/flows.md) |
| Mengonfigurasi kredensial untuk langkah alur kerja tertentu | [Kredensial alur kerja](docs/flows.md#workflow-credentials) |
| Mengonfigurasi layanan, izin aktor, CLI, API, atau MCP | [Panduan operasi](docs/operations.md) |
| Memulihkan setelah gangguan, mencadangkan home, atau memulihkannya | [Pencadangan dan pemulihan](docs/recovery.md) |
| Menghubungkan harness agen atau memperluas Forge | [Harness](docs/harness.md) · [Plugin](docs/plugins.md) · [Keterampilan operasi agen](skills/forge-operations/SKILL.md) |
| Memeriksa persyaratan, memvalidasi build, atau mengekspor kode sumber | [Persyaratan dan verifikasi](docs/support.md) · [Snapshot kode sumber](docs/source-release.md) |

<a name="debian-package"></a><a name="release-packages"></a>
[Unduh rilis](https://github.com/soulsteads/soulsteads-agent-forge/releases/latest) · [Arsip native dan paket Debian](docs/first-workflow.md#release-packages) · [Berkontribusi](CONTRIBUTING.md)

*Bagian dari [infrastruktur Soulsteads untuk tim agen](https://github.com/soulsteads/soulsteads). Forge berjalan secara mandiri; konfigurasikan sendiri setiap alur kerja dan agen atau langkah lainnya.*

<a id="license"></a>

## Lisensi

Berlisensi [Apache-2.0](LICENSE). Lihat [lisensi pihak ketiga](THIRD_PARTY_NOTICES.md) untuk inventaris dependensi.

<!-- Soulsteads project concept and direction: Scott Glover (scottgl@gmail.com). -->
