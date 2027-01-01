# Dictionaries

Install, buy, update and delete dictionaries on the **Dictionaries** page in
[Companion](../companion.md). To look words up while reading, see
[Dictionary](../ui/dictionary.md).

## Look Up Words

The **Look up** tab searches the dictionaries installed on your device. Rest
the pointer on a word in a definition to preview it, or tap the word on a
phone. With a keyboard, tab into the definition, move between words with the
arrow keys, and press Enter to open the preview. Press Enter again to open the
full entry, and Escape to close the preview.

![Looking up a word in the Look up tab with a preview open](../screenshots/companion-dictionaries-look-up.png)

## Where Dictionaries Come From

Cadmus offers dictionaries from [reader.dict](https://www.reader-dict.com) in
two sources:

- **reader.dict monolingual**: Monolingual dictionaries. They are free.
- **reader.dict paid**: Bilingual and Universal dictionaries. They are bought
  once from reader.dict, and updates are included.

There are three types of dictionary:

- **Monolingual**: explains words in their own language, such as Spanish in
  Spanish.
- **Bilingual**: translates words from one language to another, such as Spanish
  to French.
- **Universal**: translates words from every language into one language, such
  as every language to French.

The data of free and paid dictionaries is under
[CC BY-SA 4.0](https://www.reader-dict.com/legal-mentions#licensing).

## Buying a Dictionary

Paid dictionaries are bought on the reader.dict website. Check that the code on
the payment page matches the code shown in Companion.

![The payment window with the reader.dict code](../screenshots/companion-dictionaries-buy.png)

### The Email from reader.dict

After a purchase, reader.dict emails the buyer a permanent link. Keep that
email. The link opens the purchase on the reader.dict website, where you can:

- download the dictionary,
- choose **Add to a device** to restore the purchase on another device,
- see, rename or remove the devices that have access.

For a refund or a question about an order, contact
[reader.dict support](https://www.reader-dict.com/support/index.php). Include
the order number shown in the **Purchased** tab:

![The Purchased tab with the order number of a dictionary marked](../screenshots/companion-dictionaries-order-number.png)

## Restoring a Purchase

Already bought a dictionary from reader.dict? Use Restore to add it to Cadmus
without paying again. This works for dictionaries you bought:

- on the reader.dict website,
- on another device,
- before you reset Cadmus,
- in another installation, such as a test build.

To restore a purchase:

1. Open the **Purchased** tab and choose **Restore a purchase**.
2. Open the link in your purchase email from reader.dict.
3. Choose **Add to a device**.
4. Type the reader.dict code shown on the Companion page.
5. Keep Companion on while Cadmus checks.

If reader.dict rejects the license, your purchases stay listed with the status
**Needs restoring**. Restore each order with the link in its purchase email. If
that does not work, contact
[reader.dict support](https://www.reader-dict.com/support/index.php).

## Payment and Privacy

Payment details are entered only on the reader.dict website. Cadmus never sees
them. When you buy a dictionary, Cadmus sends reader.dict the dictionary, the
page language, and the name and version of the app. Later requests also send
the reader.dict license, which identifies this installation. The license stays
on your device and is stored encrypted. See
[Data encryption](../installation/data-encryption.md) for how Cadmus protects
stored data.

## Installing a Dictionary

Closing the browser does not stop an install; open the page again to see its
progress. Stopping Companion, or the device going to sleep, does stop running
and queued installs. Partial files are removed, and an older installed version
keeps working.

### Etymologies

reader.dict dictionaries can include etymologies: the history and origin of
words. Etymologies are off by default; a dictionary with them is a larger
download. Cadmus remembers your choice for that dictionary, so updates keep
it.

## Updating Dictionaries

Opening the Dictionaries page checks for updates once a day, or again if the
last check failed. **Refresh** always checks every source.

The **Wiktionary data** date says how recent a dictionary's words are.
reader.dict can also improve a dictionary without changing that date; its entry
in the **Installed** tab then says that an improved file is available and offers
**Update**.

## Adding Your Own Dictionary

You can add a dictionary you already have from the **Dictionaries** page in
Companion. You can add:

- one `.zip` file holding one dictionary, or
- one `.dict` or `.dict.dz` file with its `.index` file.

Only `.zip`, `.dict`, `.dict.dz` and `.index` files are accepted, in any
letter case. Other files are refused, and a `.dict` or `.dict.dz` file needs its
matching `.index` file.

Alternatively, copy the files by USB: put its `.index` file and its `.dict` or
`.dict.dz` file into a folder of their own inside the `dictionaries/` folder on
your device, outside `reader-dict/` and `reader-dict-paid/`. The two files
must have the same name, such as `my-dictionary.index` and
`my-dictionary.dict.dz`, then restart Cadmus.

## How Indexing Works

After you install or update a dictionary, Cadmus needs to **index** it before
you can look up words. Indexing reads every word and stores it in a database on
disk so that lookups are fast without loading the entire dictionary into memory.

Keep your device on until indexing is done. You can close Companion. If your
device goes to sleep, indexing pauses and continues when you wake it. After a
restart, Cadmus picks up where it left off. Words that are already indexed can
be looked up right away.

## Where Dictionaries Are Stored

Cadmus stores reader.dict dictionaries in different locations depending on
whether your device has an SD card and whether you are using a test build:

- **On devices with an SD card**:
  - Production: `/mnt/sd/.cadmus/dictionaries/`
  - Test build: `/mnt/sd/.cadmus-tst/dictionaries/`
- **On devices without an SD card**:
  - Production: `/mnt/onboard/.adds/cadmus/dictionaries/`
  - Test build: `/mnt/onboard/.adds/cadmus-tst/dictionaries/`

Inside the `dictionaries/` folder, free dictionaries are in
`reader-dict/<lang>/` and paid dictionaries are in `reader-dict-paid/<id>/`,
such as `es-fr` or `all-fr`. Each folder contains a `.dict.dz` (or `.dict`) and
a `.index` file.

> [!NOTE]
> If your SD card is already inserted when you upgrade Cadmus, your dictionaries
> are moved to the SD card automatically on the next boot. If you insert an SD
> card after Cadmus has already run, move the `dictionaries/` folder manually.
> See [Moving data to an SD card](../installation/migration.md#moving-data-to-an-sd-card).
