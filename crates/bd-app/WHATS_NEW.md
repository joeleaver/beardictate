# What's new in beardictate

Shown once in the app, at the first start of a new version (see
`src/whats_new.rs`). Each release is a `## <version>` heading followed by
`- ` lines, newest first; write them for the people using the app, not for
us. `site/publish.sh add` refuses a version with no section here.

## 0.1.33

- List mode no longer starts new lines by itself. Say “new line” when you want the next item (on Windows, pressing Enter works too), and stop to think in the middle of one.
- List mode no longer erases an item and types it again, and it leaves no space or period after an item. Special words and common names keep their capitals. On Windows, so does a second sentence you say soon after in the same item.
- On Linux, beardictate can’t tell when you press Enter in a list, so the next item may start with a space; saying “new line” avoids that. After a long pause in the middle of an item, check the space and punctuation there.
- Title case leaves no space at the end.
- The setting “In a list, keep going on the same item after a short pause” is gone: there’s nothing left for it to do.
- In Settings › Special words, you can copy, cut, paste, select with the mouse and dictate into the boxes.
- Settings is easier to find your way around: six pages, plainer words, and one name for each thing. Post-processing is now called tidying, both kinds of model are on the Models page, and Tidy up and Dialog are at the top of Writing.
- “Commas and periods next to a closing quotation mark”, in Settings › Writing, now works with Bear too.

## 0.1.32

- Words you say just before waking beardictate are no longer typed. Start talking after you press the shortcut.

## 0.1.31

- With Nano, a special word written in capitals no longer turns the rest of a sentence into capitals. Before, near the top of the recommended range, one such word could be typed in place of an ordinary word and everything after it came out in capitals and misspelled. Your special word is still typed in capitals when you say it.

## 0.1.30

- With Nano, a short special word no longer takes the place of an everyday word you said. Before, near the top of the recommended range, a short name could be typed instead of a word that sounded nothing like it, and higher up a sentence could come out as a string of your special words.
- Nano now finds more of your special words at the same setting: a short word gets a smaller nudge, a long one a slightly bigger one.
- The recommended range on the special words slider moves up to 2–3, and new installs start at 2.5. Your own setting isn't changed; if you had it below 2, try moving it into the new range.

## 0.1.29

- Nano no longer repeats a special word over and over. Before, a special word that is also an everyday word could be typed again and again in place of what you said.
- A special word that is an everyday word Nano already knows, like "mid", is no longer pushed in where you didn't say it; it still comes out spelled the way you listed it when you do.
- If Nano still gets stuck repeating itself with your special words, it now types what you said without them instead of the repeats.

## 0.1.28

- Nano now works with special words that are just punctuation, such as a dash. Before, a list with some of these could make Nano type nothing at all.
- Special words that are only punctuation still turn into what you listed when you say their spoken form; the recognizer just isn't nudged towards them any more, with either Nano or Nemotron.
- Nano no longer slips short, everyday special words like "OK" in between the words you said.

## 0.1.27

- Nano no longer types rows of dots or dashes instead of your words, as it did on some computers.
- If you use Nano, beardictate asks you to download its updated model once when it starts (about 515 MB). Nemotron users have nothing to download.
- If Nano ever gets stuck repeating one thing, it now types nothing for that sentence instead of a row of it.
- Once the new Nano is in, Settings › Models offers to delete the old one to free the space.

## 0.1.26

- A second speech recognizer to choose from: Cohere Transcribe 2 Nano. It gets more of your words right than Nemotron and uses much less of your processor, but a sentence’s words appear when you pause rather than as you speak.
- Nemotron stays the default: it puts words on the page as you speak, and works the processor harder.
- To try Nano, open Settings › Models and press Download next to it (about 540 MB). Once it’s in, choose it there and it loads straight away. You can switch back to Nemotron the same way at any time.

## 0.1.25

- When your microphone stops working while always listening is on, beardictate now counts it as back only once it starts sending sound, not as soon as it opens, so it no longer looks awake while hearing nothing. If you chose a microphone in Settings, it looks for that one for a few seconds before falling back to your computer’s default.
- If the microphone comes back within a minute, beardictate stays awake; after longer, it comes back asleep. A “go to sleep” you said just before the microphone went is kept.
- Changing the microphone and the mode at the same time now uses the new microphone and its own volume.
- Switching models frees the old tidying model before the new one loads, so they’re never both in memory.
- Anything you said while the bear was asleep is no longer typed when you switch from always listening to the shortcut.
- What you say during a microphone test in Settings is never typed, and spoken commands other than waking and sleeping do nothing during one. The test now ends when you close Settings or leave its page, or when its listening stops (your shortcut ends the dictation, or the microphone is turned off); two quick clicks on Test no longer leave it on. Before, it could stay on and nothing you dictated afterwards was typed. A test that can’t start, say while models are loading, now tells you why.
- To work out why some microphones stop sending sound, the information beardictate sends now includes the microphones it uses, your audio and USB driver versions, and when microphones come and go or the computer sleeps and wakes. ALPHA-NOTICE.txt lists it all.

## 0.1.24

- A name in your special words should now rarely be typed several times (“Claude Claude Claude”) when you said it once.
- If your microphone is on but sends no sound (some USB microphones do for a while after the computer starts), beardictate notices and tells you. With always listening on, it keeps reopening the microphone and picks it up once it sends sound. Meanwhile the bear glows amber; while it’s asleep, press your shortcut or click the bear to try straight away.
- In a list, when you pause briefly in the middle of an item and carry on before the sentence ends, the rest goes on the same item instead of a new line. Writing › Pauses and lists turns it off.
- Putting the bear to sleep straight after you speak no longer loses what you said: a word or a sentence still being said, or waiting to see if you’d go on, is typed before the bear sleeps.
- If you pause to think mid-sentence and get a full stop there, set how long beardictate waits before it ends a sentence: Writing › Pauses and lists › Pause that ends a sentence. Once it has heard enough of your pauses, it suggests a wait for you there; it only changes when you press “Use”.

## 0.1.23

- When your microphone stops working (unplugged, or Windows resets it), beardictate now gets it back by itself. Meanwhile the bear glows amber; press your shortcut or click the bear to try straight away.
- If another program holds your shortcut, beardictate keeps trying and takes it as soon as it’s free.
- Words that couldn’t be typed (say, while you held Ctrl) are no longer lost: they wait for you to let go, and anything left over is kept together on the clipboard. A small “!” on the bear tells you to press Ctrl+V.
- Say “hyphen” or “dash” for a hyphen: “well hyphen known” gives well-known.
- With Writing › Numbers set to the style guide, dates and years come out as numbers: “November sixth, twenty twenty six” gives November 6, 2026.
- No capital letter after a comma when you carry on in a new dictation, in your app and in the Bear Pad.
- Special words can start or end with a space: type the space, or write <space>.
- New in the last versions, in case you missed them: “bear, start a list” / “bear, end the list”, and “bear, title case”, “bear, all caps”, “bear, lowercase”, “bear, normal case”. They’re in the bear’s menu too.
