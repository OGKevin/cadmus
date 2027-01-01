# Dictionaries

Cadmus uses offline dictionaries to define words while you read. The
dictionaries live on your e-reader, so they keep working without an internet
connection once installed.

You install, update and delete dictionaries from the **Dictionaries** page in
[Companion](../companion.md). To look words up while reading, see
[Dictionary](../ui/dictionary.md).

You need Wi-Fi on your e-reader and a browser on another device, such as a
phone or computer.

## Opening the Dictionaries Page

1. Open **Main Menu → Companion** on your e-reader.
2. Scan the QR code or enter the web address in your browser.
3. Enter the PIN shown on your e-reader.
4. Choose **Dictionaries** from the Companion page or menu.

The page has three tabs: **Look up**, **Installed** and **Available**. The
**Installed** and **Available** tabs show how many dictionaries they hold.

### Look Up Words

The **Look up** tab searches the dictionaries installed on your e-reader. Type a
word and choose **Look up**, or choose a suggestion as you type. To search only
one dictionary, choose it beside the search field.

Results are grouped by dictionary. On a wide screen, the dictionaries are listed
beside the results with how many matches each has. On a narrow screen, the
results are stacked by dictionary and can be collapsed. When no dictionary has
an entry for the word, the tab offers similar spellings if there are any.

Rest the pointer on a word in a definition to preview it, or tap the word on a
phone. With a keyboard, tab into the definition, move between words with the
arrow keys, and press Enter to open the preview. Press Enter again to open the
full entry, and Escape to close the preview. Use the back and forward arrows
above the results to move through the words you have opened. A new search starts
a new trail.

While a dictionary is still being indexed, its results may be incomplete and the
tab says so.

![Looking up a word in the Look up tab with a preview open](../screenshots/companion-dictionaries-look-up.png)

### Installed

The **Installed** tab lists the dictionaries on your e-reader. Each one shows
its name, source or **Added manually**, version, size on the e-reader, whether
it has etymologies, and whether an update is available or indexing is still
running.

With nothing installed, the tab says so and offers to open the **Available**
tab.

When an update is available, the entry shows both versions and offers
**Update**. If more than one dictionary has an update, **Update all** shows how
many updates there are.

![The Installed tab of the Dictionaries page](../screenshots/companion-dictionaries-installed.png)

### Available

The **Available** tab lists every reader.dict dictionary in one list, sorted by
name. Each entry shows its name, source, number of words and release date.
Dictionary names appear in your language, with the language's own name for a
monolingual dictionary.

Use the search field and the language filter to find a dictionary. The page
shows how many dictionaries match. If nothing matches, it says so and offers
to clear the search and filter. A dictionary that is already installed says so
instead of offering **Install**.

![The Available tab of the Dictionaries page](../screenshots/companion-dictionaries-available.png)

## Installing a Dictionary

1. Open the **Available** tab.
2. Find the dictionary you want.
3. Choose **Install**.

Installs run one at a time. Any install that is running, queued or failed
appears above the tabs with its progress and the size downloaded so far. More
than one dictionary can be queued; each waits for the one before it. Choosing
**Install** for the same dictionary again does not start a second download.

Choose **Cancel** on an install to stop it. If an install fails, the page shows
why and offers **Retry** and **Dismiss**.

> [!IMPORTANT]
> Closing the browser does not stop an install. Open the page again to see its
> progress. Stopping Companion on the e-reader, or the e-reader going to sleep,
> does stop running and queued installs. Partial files are removed, and an
> older installed version keeps working.

### Etymologies

reader.dict monolingual dictionaries can include etymologies: the history and
origin of words. Before downloading one, Cadmus asks **Include etymologies?**.
Etymologies are off by default; a dictionary with them is a larger download.

Cadmus remembers your choice for that dictionary, so updates keep it. To change
it later, open **Details** on the installed dictionary and download it again
with the other choice.

## Updating Dictionaries

Cadmus checks reader.dict only when you open the Dictionaries page or choose
**Refresh**. It does not check in the background. The page shows known
dictionaries at once and adds changes when the check finishes.

If the source cannot be checked, the page names it, says how old its list is,
and offers to try again. A dictionary removed from the source catalogue stays
installed and usable, and has no update.

Choose **Update** on one dictionary, or **Update all** to update every
dictionary with an update. Each updated dictionary keeps its etymology choice.

## Deleting a Dictionary

Choose **Delete** on a dictionary. Cadmus asks you to confirm, naming the
dictionary. Deleting removes the dictionary and its files from the e-reader, so
it no longer answers lookups.

For a dictionary marked **Added manually**, the confirmation warns that Cadmus
cannot download it again.

## Where Dictionaries Come From

Cadmus offers monolingual dictionaries from **reader.dict**, where a word and
its definition are in the same language. They are free under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) and published
at <https://www.reader-dict.com>.

**Details** on a dictionary shows its source, website, version, number of words
and licence.

## Adding Your Own Dictionary

You can add a dictionary you already have from the **Dictionaries** page in
Companion.

1. Choose **Add your own dictionary**.
2. Choose or drop the files. You can add:
   - one `.zip` file holding one dictionary, or
   - one `.dict` or `.dict.dz` file with its `.index` file.
3. Cadmus suggests a name from the file name. Change it if you like, and choose
   the language of the words if you know it. With no language, the dictionary
   is searched for every book.
4. Choose **Upload**.

File types are checked without regard to upper or lower case. Only `.zip`,
`.dict`, `.dict.dz` and `.index` files are accepted. Other files are named and
refused, and a `.dict` or `.dict.dz` file needs its matching `.index` file. You
can choose the two files one after the other and remove either before starting.

![Adding your own dictionary](../screenshots/companion-dictionaries-upload.png)

The page shows the progress in bytes and percent. Keep the page open until the
upload finishes. Choose **Cancel upload** to stop it; nothing is added. If the
files cannot be read or the e-reader does not have enough space, Cadmus says so
and adds nothing.

When the upload finishes, the dictionary appears in the **Installed** tab as
**Added manually**, and Cadmus starts indexing it. Cadmus can delete it, but it
cannot update it or download it again.

Alternatively, copy the files by USB: put its `.index` file and its `.dict` or
`.dict.dz` file into a folder of their own inside the `dictionaries/` folder on
your e-reader, outside `reader-dict/`. The two files must have the same name,
such as `my-dictionary.index` and `my-dictionary.dict.dz`, then restart Cadmus.

## How Indexing Works

After you install or update a dictionary, Cadmus needs to **index** it before
you can look up words. Indexing reads every word in the dictionary and stores
it in a database on disk so that lookups are fast without loading the entire
dictionary into memory. This is especially important on devices with limited
memory.

The dictionary's entry in the **Installed** tab shows the indexing progress.
Indexing runs in the background, so you can keep reading while it runs. Words
that have already been indexed are available for lookup right away, so you may
get partial results until indexing finishes.

Indexing continues after Companion is closed. If your e-reader restarts or
shuts down while indexing is still running, Cadmus picks up where it left off
the next time it starts. It does not start over from the beginning.

Cadmus handles indexing automatically when you install, update or delete a
dictionary; you do not need to start it yourself.

## Where Dictionaries Are Stored

Cadmus stores reader.dict dictionaries in different locations depending on
whether your device has an SD card and whether you are using a test build:

- **On devices with an SD card**:
  - Production: `/mnt/sd/.cadmus/dictionaries/reader-dict/<lang>/`
  - Test build: `/mnt/sd/.cadmus-tst/dictionaries/reader-dict/<lang>/`
- **On devices without an SD card**:
  - Production: `/mnt/onboard/.adds/cadmus/dictionaries/reader-dict/<lang>/`
  - Test build: `/mnt/onboard/.adds/cadmus-tst/dictionaries/reader-dict/<lang>/`

Each language gets its own subfolder under `reader-dict/`. Each folder contains
a `.dict.dz` (or `.dict`) and a `.index` file.

> [!NOTE]
> If your SD card is already inserted when you upgrade Cadmus, your dictionaries
> are moved to the SD card automatically on the next boot. If you insert an SD
> card after Cadmus has already run, move the `dictionaries/` folder manually.
> See [Moving data to an SD card](../installation/migration.md#moving-data-to-an-sd-card).
