# Rencana peningkatan Deskframe

Targetnya satu alur yang enak dipakai dari awal sampai akhir. Masuk mode edit, pilih jendela yang tepat, geser atau ukur dengan presisi, simpan susunan, lalu keluar tanpa memulihkan desktop secara manual.

| Urutan | Yang dikerjakan | Syarat siap |
|---|---|---|
| 1. Input dan seleksi | Bedakan klik dan drag dengan ambang gerak. Perjelas jendela aktif, multiseleksi, grup, dan posisi atau ukuran terkunci. Tambah kursor resize yang sesuai arah, dan rapikan Esc, pembatalan gesture, serta klik kanan Properties. | Uji mouse fisik untuk klik, marquee, delapan handle, klik kanan, Ungroup, dan pemulihan input di Windows 10 serta 11. |
| 2. Gerak, resize, dan smart guide | Prioritaskan jendela terdekat pada baris atau kolom yang sama. Kunci kandidat sampai melewati ambang lepas. Kaitkan guide ke frame hasil verifikasi dan tampilkan alasan kalau ukuran aplikasi dibatasi. Pertahankan jarak relatif saat drag kelompok. | Tepi dan ukuran yang ditampilkan cocok dengan DWM. Dua gap 16 px terukur tepat. Kandidat tetap stabil saat pointer bergerak bolak-balik di ambang snap. |
| 3. Properties dan alat susun | Buat panel ringkas di dekat seleksi, dengan Enter untuk komit, Esc untuk batal, dan nilai campuran yang jelas. Tampilkan referensi alignment, nilai gap aktual, serta preview untuk distribusi dan Tidy Up. Isi satu transaksi undo untuk setiap gesture atau komit. | Alur klik kanan hingga memasukkan posisi atau ukuran bisa selesai dengan keyboard. Preview dan readback sepakat. Undo mengembalikan posisi sebelum aksi. |
| 4. Monitor, siklus hidup, dan kinerja | Uji Windows 10/11, skala 100% + 150%, koordinat negatif, monitor lepas-pasang, fullscreen, jendela lambat dan yang tertutup saat drag. Kurangi salinan bitmap dan pembaruan lintas proses. Bandingkan jalur GDI dan komposisi GPU menggunakan beban yang sama sebelum mengganti renderer. | Target p95 render dan submit ≤16,7 ms pada 1080p. Ukur terpisah latensi input ke gambar, CPU idle, waktu startup dan memori. Laporkan juga hasil 4K dan mixed DPI. |
| 5. Preset dan rilis | Perkuat identitas jendela untuk banyak dokumen sejenis, preview pemetaan preset, tampilkan jendela yang belum cocok, dan tambahkan undo untuk grup serta penerapan preset. Tangani konflik hotkey, perbaiki instalasi dan upgrade, lalu jalankan regresi di aplikasi sehari-hari. | Uji dua jendela berjudul sama, restart dengan urutan berbeda, restore setelah monitor dipindah, dan undo setelah satu jendela tertutup. Hasil dicatat per aplikasi. |

## Urutan rilis

Patch berikutnya fokus pada seleksi dan gesture, mulai dari masalah Ungroup yang terlihat sekarang. Setelah itu kerjakan snap dan feedback visual sebagai satu paket agar panduan dan posisi akhirnya bisa diuji bersama. Panel dan preset menyusul setelah perilaku drag stabil.

Jadikan Notepad, File Explorer, Edge atau Chrome, VS Code, dan aplikasi media sebagai matriks uji. Simpan hasil dari frame DWM dan rekaman uji visual untuk setiap perubahan perilaku. Angka di tabel adalah target pengujian. Hasil yang sudah terukur ada di [RESULTS.md](RESULTS.md).
