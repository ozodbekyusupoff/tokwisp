---
title: Tez boshlash
description: TokWisp'ni o'rnatish va birinchi natijani ko'rish.
---

# TokWisp: tez boshlash

TokWisp dasturlash agentlari (Claude Code, Codex va boshqalar) uchun yordamchi dastur. Testlar va build buyruqlari ko'p matn chiqaradi. TokWisp bu matnni model o'qishidan oldin qisqartiradi, shunda token kamroq sarflanadi. Xatolar, fayl yo'llari va qator raqamlari joyida qoladi.

Dastur butunlay bepul, kodi ochiq (MIT litsenziyasi). Hammasi o'z kompyuteringizda ishlaydi, ro'yxatdan o'tish kerak emas.

## 1. O'rnatish

macOS va Linux:

```sh
curl -fsSL https://tokwisp.web.app/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://tokwisp.web.app/install.ps1 | iex
```

Node.js bo'lsa, shunday ham mumkin:

```sh
npx -y github:ozodbekyusupoff/tokwisp init
```

Bu usulda dastur `~/.tokwisp/bin` papkasiga tushadi. `tokwisp` va `tw` buyruqlari ishlashi uchun shu papkani `PATH` ga qo'shing:

```sh
export PATH="$HOME/.tokwisp/bin:$PATH"
```

TokWisp npm ro'yxatida yo'q. Shuning uchun `npm install tokwisp` ishlamaydi.

## 2. Agentga ulash

```sh
tokwisp init
```

Dastur kompyuteringizdagi agentlarni topadi, nimani o'zgartirishini ko'rsatadi va ruxsat so'raydi. Sozlama faylini o'zgartirishdan oldin undan nusxa olib qo'yadi. Hech narsani o'zgartirmasdan ko'rish uchun:

```sh
tokwisp init --dry-run
```

Keyin ochiq turgan agentni qayta ishga tushiring. Codex'da `/hooks` ni ochib, TokWisp'ga ruxsat bering.

## 3. Tekshirish

```sh
tokwisp doctor
```

Muammo bo'lsa, uni qanday tuzatish ham yoziladi.

## 4. Ishlatish

Odatdagidek ishlayvering. Matn qisqargan bo'lsa, oxirida shunday qator turadi:

```text
[TokWisp: 77 of 96 lines left out · full text: tw expand tw_w4rrtawjh5]
```

Bu "96 qatordan 77 tasi tushirib qoldirildi" degani. To'liq matn kerak bo'lsa, o'sha buyruqni yozing. `PATH` dagi `tw` TokWisp bo'lmasa, qatorda `tokwisp` yoki dasturning to'liq yo'li turadi:

```sh
tokwisp expand tw_w4rrtawjh5
```

## 5. Natijani ko'rish

```sh
tokwisp stats
tokwisp dashboard
```

Birinchisi raqamlarni terminalda chiqaradi, ikkinchisi brauzerda sahifa ochadi.

## Bilib qo'ying

- Claude Code'da xato bilan tugagan buyruq matni odatdagi sozlamada qisqarmaydi, chunki Claude Code bunga ruxsat bermaydi. Codex, Cursor va Gemini CLI'da esa hech bir buyruq natijasi qisqarmaydi.
- Buni o'zgartirish uchun buyruqni TokWisp o'zi ishga tushirishi kerak: `tokwisp config set wrap always`. **Ogohlantirish:** buyruq qatorida (masalan, `--disallowedTools` bilan) yoki server orqali berilgan taqiqni TokWisp ko'ra olmaydi, shuning uchun taqiqlangan buyruq ham ishlab ketishi mumkin. Shunday taqiqlardan foydalansangiz, `wrap` ni yoqmang. Yoqilganda agent ko'proq ruxsat so'rashi ham mumkin.
- Claude Code to'liq matnni chiqaradigan buyruqni (`tw expand`) ishlatishdan oldin sizdan ruxsat so'raydi. Har safar so'ramasligi uchun `~/.claude/settings.json` faylidagi `permissions.allow` ro'yxatiga `"Bash(tw expand *)"` qatorini qo'shing.
- TokWisp obuna limitini oshirmaydi va aylanib o'tmaydi.
- Claude uchun token soni taxminiy, chunki Anthropic hozirgi modellarining hisoblagichini e'lon qilmagan.

## O'chirish

Vaqtincha to'xtatish va qayta yoqish:

```sh
tokwisp disable
tokwisp enable
```

Butunlay olib tashlash:

```sh
tokwisp uninstall
```

Bu buyruq agent sozlamalarini avvalgi holiga qaytaradi. Saqlangan ma'lumotlarni ham o'chirish uchun oxiriga `--purge` qo'shing.

Batafsil qo'llanma (ingliz tilida): [docs/guide](../guide/quick-start.md).

Muallif: [Ozodbek Sobirjonovich](https://ozodbeksobirjonovich.uz)
