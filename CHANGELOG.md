# Changelog

Concise patch notes for development versions, carried from `dev` through the release channels. Dates record when changes entered `dev`; a version listed here is not necessarily a published release. [GitHub Releases](https://github.com/LunchBox951/pokeemerald-rs/releases) records published builds and their artifacts.

[`RELEASE.md` §Changelog](RELEASE.md#changelog) owns the update policy and entry format. Versions follow the repository's `FINAL.MAJOR.MINOR.PATCH` scheme.

## [0.0.159.0] - 2026-12-28

- The Oldale Pokémon Center escalators now lock your controls and play the ride with its fade-out and fade-in, then walk you off east on the other floor with the original game's timing. The escalator sound and the floor's music are not played yet.

## [0.0.158.0] - 2026-12-25

- When your Pokémon grows a level in a battle that shows its text, the game now tells you so and waits for you to press a button before it carries on. The level-up jingle and the box of stat changes are not shown yet.

## [0.0.157.0] - 2026-12-24

- In loud parts of the music, the chiptune-style instruments now blend with the rest of the soundtrack as they do on mGBA, instead of standing out louder than the original.

## [0.0.156.0] - 2026-12-23

- The rival battle on Route 103 and the battles with trainers who spot you there now show their battle text and wait for you to read it: each Pokémon sent out, the trainer's words on losing, your prize money, and the message when you are out of usable Pokémon. Level-up messages are not shown yet.

## [0.0.155.0] - 2026-12-20

- Townspeople and Pokémon who wander or patrol now walk smoothly from tile to tile with their walking animation, instead of jumping between tiles while standing still.

## [0.0.154.0] - 2026-12-07

- General improvements in preparation for sound effects: music and effects now share one audio session. No effect is audible yet.

## [0.0.153.0] - 2026-12-06

- General improvements in preparation for Double Kick and Bonemerang: each now strikes twice in one turn, or once if the first strike knocks the target out, as in the original game.
- The asset pack format changed, so the game asks you to import your ROM again once.

## [0.0.152.0] - 2026-12-05

- General improvements in preparation for music, sound effects and cries playing together. Nothing new is audible yet.

## [0.0.151.0] - 2026-11-29

- General improvements in preparation for the early-game background music: the asset pack now carries every instrument and sample the opening area's songs need.

## [0.0.150.0] - 2026-11-29

- The CONTINUE window on the main menu now shows your player name, play time and badge count, as in the original game.
- General improvements in preparation for smarter opposing trainers: they can now weigh moves that lower your Pokémon's accuracy, as in the original game.
- Bag pockets you did not change keep their place after you toss or swap an item.

## [0.0.149.0] - 2026-11-28

- General improvements in preparation for the party and summary screens: they now respond to the controller, moving between Pokémon, viewing summary pages, switching party order and handling held items. They are not yet drawn on screen or opened from the start menu.

## [0.0.148.0] - 2026-11-28

- Battle messages that stop at a page prompt now show the bobbing down arrow while they wait for a button press, as in the original game.
- General improvements in preparation for more battle moves: Mist Ball can lower the target's Special Attack, Psywave deals damage that varies with the user's level, and Recover and Slack Off restore the user's HP, as in the original game.

## [0.0.147.0] - 2026-11-27

- BAG is now the first choice on the field start menu. Choosing it fades the field to black, opens the Bag with your saved items, and closing it fades back to the field with the start menu reopened on BAG, as in the original game. The Bag tidies its pockets when you open it, and it remembers where you were when you reopen it. Items you rearranged or tossed stay that way while you play, and are kept in your save file once you SAVE. Using and registering items from the field Bag are still being prepared.
- Aurora Beam can now lower the target's Attack. Hyper Cutter, Clear Body, White Smoke and Shield Dust block the drop, as in the original game.

## [0.0.146.0] - 2026-11-26

- Choosing TAKE on a lead Pokémon holding MAIL now asks whether to send the removed MAIL to your PC. YES stores it in your PC's mailbox, or says the mailbox is full; NO offers to return the MAIL to your BAG with its message erased, as in the original game.

## [0.0.145.0] - 2026-11-24

- General improvements in preparation for the Game Corner: your save now keeps a coin balance as the original game stores it. Nothing in the game gives, spends or shows coins yet.

## [0.0.144.0] - 2026-11-23

- Trainer battles on Route 103 now use your whole party: when your lead faints, a healthy reserve is sent out, and every Pokémon that fought keeps its changes after the battle, as in the original game. A trainer battle does not start while one of your healthy Pokémon cannot take part yet.

## [0.0.143.0] - 2026-11-23

- General improvements in preparation for the Route 103 trainers' defeat lines. The asset pack format changed, so the game asks you to import your ROM again once.

## [0.0.142.0] - 2026-11-23

- Townspeople who wander or patrol in the original game now move around their areas instead of standing still.

## [0.0.141.0] - 2026-11-22

- General improvements in preparation for False Swipe: the move now leaves its target with at least 1 HP instead of knocking it out, as in the original game.

## [0.0.140.0] - 2026-11-22

- Your play time is now counted while a game is running, in the field, in battles and in menus alike, and is kept in your save, as in the original game.

## [0.0.139.0] - 2026-11-21

- Pokémon in your party now grow friendlier as you walk, as in the original game.

## [0.0.138.0] - 2026-11-21

- Pokémon with the Flame Body ability, such as Magmar and Slugma, can now take part in battles: an attacker that makes contact with one may be burned, as in the original game.

## [0.0.137.0] - 2026-11-21

- General improvements in preparation for music that changes speed during play, as the Berry Blender's does in the original game.

## [0.0.136.0] - 2026-11-20

- General improvements in preparation for faithful Game Boy sound: a note that slides past the highest pitch the moment it starts is now cut off the way the original hardware cuts it off.

## [0.0.135.0] - 2026-11-16

- Wild battles now show their text and wait on it: random and party encounters play the introduction, send-out and run-attempt messages, and the battle ends only once the last message is answered and its pause has elapsed, so your party, lead and any white-out wait for the text. A reserve sent out mid-battle is shown by its nickname, and the wild Pokémon's health sets the switch-in wording.

## [0.0.134.0] - 2026-11-16

- Pokémon with the Color Change ability, such as Kecleon, are now supported in battle: after surviving a damaging move they change to that move's type, with a message, as in the original game.

## [0.0.133.0] - 2026-11-15

- Page prompts in dialogue now show the bobbing down arrow while they wait for A or B, in field messages and in Professor Birch's opening speech, as in the original game.

## [0.0.132.0] - 2026-11-15

- Bite, Headbutt and Astonish can now make the target flinch and lose its turn, as in the original game, which also lets Lotad, Zigzagoon and Poochyena that know them take part in battles, including Route 104's Haley.

## [0.0.131.0] - 2026-11-15

- Game Boy sound-channel volume envelopes now fade at the hardware's own 64 Hz ticks, so the opening-area music's square and noise instruments decay as on the original hardware.

## [0.0.130.0] - 2026-11-15

- Pokémon with the Trace ability, such as Ralts, can now take part in battles: they copy the opposing Pokémon's ability as they enter, as in the original game.

## [0.0.129.0] - 2026-11-15

- Yawn can now be used in battle: the target grows drowsy and falls asleep at the end of the following turn unless something prevents it, so Petalburg Woods' Slakoth fights with its real moves as in the original game.

## [0.0.128.0] - 2026-11-14

- General improvements in preparation for Pokémon cries that start partway through their sample, as the original game's cry data asks.

## [0.0.127.0] - 2026-11-14

- Importing from your ROM now brings in the tall-grass rustle graphics, so the grass animates around you on a ROM-imported pack too.

## [0.0.126.0] - 2026-11-13

- General improvements in preparation for Pokémon with Speed Boost, such as Ninjask and Yanma: the ability now raises Speed at the end of each turn in battle, as in the original game. No Pokémon you can meet yet has it.

## [0.0.125.0] - 2026-11-13

- General improvements in preparation for dialogue text that changes colour mid-line, with highlighted and shadowed words.

## [0.0.124.0] - 2026-11-13

- General improvements in preparation for game statistics, such as a count of the steps you take.

## [0.0.123.0] - 2026-11-13

- General improvements in preparation for faithful music: the sound engine can now follow a song's instructions for how quickly one part's notes swell in, fade, hold and die away. No current song uses them yet, so nothing sounds different.

## [0.0.122.0] - 2026-11-13

- General improvements in preparation for faithful Game Boy sound: a note that slides up past the highest pitch no longer cuts out abruptly, matching the original hardware.
## [0.0.121.0] - 2026-11-12

- The Bag's pocket arrows now show which way you can switch pockets, and the bag shakes as you move through its lists, as in the original game.

## [0.0.120.0] - 2026-11-11

- General improvements in preparation for the Secret Base jump and spin mats.

## [0.0.119.0] - 2026-11-09

- A traded Pokémon above the level your badges allow can now disobey in battle as in the original game: it may loaf around, use one of its other moves instead, begin to nap and fall asleep, or hurt itself. Obedience for a traded Mew or Deoxys is still being prepared.

## [0.0.118.0] - 2026-11-09

- General improvements in preparation for tossing items from the Bag, with the how-many prompt and confirmation from the original game.

## [0.0.117.0] - 2026-11-08

- People and objects that look around now turn on the spot to a random direction after a random pause, as in the original game, without ever walking: this covers the items and dolls in both upstairs bedrooms, and the people and items on Route 101 and Route 103, where the woman faces only down or right. A trainer of that kind who sees you run close by turns toward you early.

## [0.0.116.0] - 2026-11-07

- The first battle on Route 101 now shows its battle text and waits on it. The wild Pokémon's appearance, each move, its result, and the experience award print in the battle message box at your text speed, and a turn or the end of the battle begins only once its message has been read and the original game's short pause after it has passed. Press A or B to move on at each prompt. The rest of the battle screen is still being prepared, and battles other than this first one do not show their messages yet.

## [0.0.115.0] - 2026-11-07

- Townsfolk standing in tall grass, such as the boy on Route 101, now show the grass around their feet as the player does.

## [0.0.114.0] - 2026-11-07

- Cute Charm now works in battle: a Pokémon with it has a one-in-three chance of making an opposite-gender attacker fall in love when that attacker hits it with a contact move and both survive the hit, and the infatuated Pokémon can be immobilized by love just as after Attract. It does not take hold on Pokémon with Oblivious, of the same gender, without a gender, or already in love. Miguel on Route 103 is still refused until his other moves are modelled.

## [0.0.113.0] - 2026-11-06

- Attract can now be used in battle: it infatuates an opposite-gender target that is not already in love and lacks Oblivious, and an infatuated Pokémon has a 50% chance each turn of being immobilized by love, which also ends a Rollout series, as in the original game. Switching out or fainting clears it. Miguel on Route 103 is still refused until Cute Charm is modelled.

## [0.0.112.0] - 2026-11-06

- General improvements in preparation for on-screen battle text: the battle text box can print each message at the chosen text speed, with the original game's pauses and button prompts. Battles do not show or wait on these messages yet.

## [0.0.111.0] - 2026-11-06

- Continue no longer fails on a save whose lead Pokémon is badly poisoned: it loads and battles, taking toxic damage that grows each turn, and its saved poison stays exactly as the original game stores it.

## [0.0.110.0] - 2026-11-06

- A trainer who spots you now stays where they stopped to challenge you after the battle, blocking that tile and watching from it, instead of snapping back to their starting spot.

## [0.0.109.0] - 2026-11-06

- Fixed-facing townsfolk now run on the overworld frame: they hold their authored facing, keep any turn a script gave them until they leave the screen, and face their authored way again when they come back into view or after a warp.

## [0.0.108.0] - 2026-11-06

- The Oldale Pokémon Center escalators now carry you between floors, and you step off facing the counter as in the original game. The escalator ride animation is still being prepared.

## [0.0.107.0] - 2026-11-05

- Leech Seed is now modelled in battle: the seeded Pokémon loses an eighth of its maximum HP at the end of each turn, and whichever Pokémon is in battle on the side that planted the seed recovers the HP lost, even if it replaced the one that planted it; Grass-type Pokémon are immune, as in the original game. Daisy on Route 103 can now be fought and uses it. Liquid Ooze is still being prepared, so a battle that pairs Leech Seed with a Liquid Ooze holder is still refused.
- Rollout and Ice Ball can now be used in battle: their power doubles over a series of up to five turns, and the series ends early when the move misses or its user is stopped, as in the original game. Isabelle on Route 103 can now be fought and uses Rollout.
- A Pokémon holding an Oran Berry now eats it at the end of a turn when its HP is at or below half, recovering 10 HP, and the Berry is used up, as in the original game. Battles with other held items that have an effect are still refused.
- The START menu now has a TAKE entry that moves your lead Pokémon's held item into the BAG, so a held item the game cannot yet battle with can be removed before a fight.

## [0.0.106.0] - 2026-11-05

- Button icons now appear in dialogue and the opening speech where the text names a button. The asset pack format changed, so the game asks you to import your ROM again once.

## [0.0.105.0] - 2026-11-04

- Flame Wheel and Sacred Fire can now be used in battle: they may burn the target, a frozen user thaws as it uses them, and a Fire-type hit thaws a frozen target, as in the original game.

## [0.0.104.0] - 2026-11-04

- Mud-Slap can now be used in battle and lowers the target's accuracy, so Mudkip fights with its real level-6 move as in the original game.

## [0.0.103.0] - 2026-11-04

- Wave notes now play for their set length and hold their final sound when the length expires, as part of ongoing work to match the original Game Boy sound.

## [0.0.102.0] - 2026-11-04

- General improvements in preparation for faithful message text: the text printer now honours a minimum letter spacing and clears the gap after each letter as the original game does.

## [0.0.101.0] - 2026-11-04

- General improvements in preparation for the page-prompt arrow in message boxes: both pack sources now carry the text printer's down-arrow graphic.

## [0.0.100.0] - 2026-11-03

- A Pokémon that was frozen when you saved now loads and battles: it thaws on a one-in-five chance each turn and Shed Skin can cure it, as in the original game.

## [0.0.99.0] - 2026-11-03

- A Pokémon that levels up in battle now moves its HP by the change in its maximum HP, as the original game does, and a fainted Pokémon is no longer healed by a level-up. The level-up counts the effort values (EVs) the Pokémon has earned, so its stats grow as they do in the original game.
- Loading a save now keeps each Pokémon's saved HP and stats exactly as stored instead of recalculating them, and saving writes them back unchanged.

## [0.0.98.0] - 2026-11-03

- Slakoth and Slaking can now take part in battles, and Truant makes them loaf around every other turn as in the original game.

## [0.0.97.0] - 2026-11-03

- Trainers who spot you now look from where they are actually standing and facing, not from where the map first placed them.

## [0.0.96.0] - 2026-11-03

- Game music now comes back on its own when the sound device is unplugged or changed, and starts once a sound device is connected if none was there at launch.

## [0.0.95.0] - 2026-11-03

- General improvements in preparation for faithful Game Boy sound-channel note lengths.

## [0.0.94.0] - 2026-11-03

- General improvements in preparation for Pokémon cries imported from your ROM.

## [0.0.93.0] - 2026-11-03

- General improvements in preparation for background music extracted from your game files.

## [0.0.92.0] - 2026-11-03

- Both asset pack sources now carry the battle artwork and palettes of eleven more early-route Pokémon: Poochyena, Mightyena, Wurmple, Silcoon, Beautifly, Cascoon, Dustox, Zigzagoon, Linoone, Wingull and Pelipper, in preparation for drawing them in battle.

## [0.0.91.0] - 2026-11-03

- General improvements in preparation for battle messages.

## [0.0.90.0] - 2026-11-03

- Your whole party now joins wild battles: when your lead faints, a healthy reserve takes over instead of the game treating the battle as lost, and every Pokémon that fought keeps its own post-battle state.

## [0.0.89.0] - 2026-11-03

- General improvements in preparation for the naming screen: the keyboard pages, cursor, avatars and controls now draw from the asset pack at the original game's positions.

## [0.0.88.0] - 2026-11-02

- Importing from your ROM now brings in the naming screen's keyboard graphics, palettes and layouts.

## [0.0.87.0] - 2026-11-02

- People and objects around Littleroot, Oldale and the early routes are now drawn with their own graphics and sizes, indoors and out: the moving truck, boxes, dolls, Vigoroth, item balls, Birch's bag, the Zigzagoon and Route 103's berry trees. They overlap the player and each other in the original order, and characters keep the correct pose when they turn to face you.

## [0.0.86.0] - 2026-11-02

- Walking through tall grass now shows the grass rustling effect under and around the player.

## [0.0.85.0] - 2026-10-31

- General improvements in preparation for choosing your starter from Birch's bag: moving the hand between the three Poké Balls, previewing Treecko, Torchic or Mudkip, and confirming with YES or NO.

## [0.0.84.0] - 2026-10-30

- General improvements in preparation for the message shown when a Pokémon faints from poison in the field. The asset pack format changed, so the game asks you to import your ROM again once.

## [0.0.83.0] - 2026-10-30

- A Pokémon that was burned when you saved now fights as burned: it takes burn damage at the end of each turn and its physical attacks do half damage unless it has Guts, as in the original game. Burn by a move in battle is still being prepared.

## [0.0.82.0] - 2026-10-29

- The title screen now fades in from white over the loaded title on boot and when you press B on the main menu, with the music starting partway through the fade as in the original game.

## [0.0.81.0] - 2026-10-28

- Pressing B on the main menu now returns to the title screen with a white fade, as in the original game.

## [0.0.80.0] - 2026-10-28

- Wild and trainer Pokémon with Effect Spore can now put an attacker to sleep, poison it or paralyze it when it hits them with a contact move.

## [0.0.79.0] - 2026-10-28

- A poisoned Pokémon now loses HP as you walk, faints at 0 HP, and if your whole party faints on the field you white out as in the original game. Saves now remember poison, paralysis and sleep.

## [0.0.78.0] - 2026-10-27

- The Bag now shows a TM or HM's move type, power, accuracy and PP while its menu is open.
- The Bag now shows scroll arrows for long lists and lets you reorder items with SELECT.

## [0.0.77.0] - 2026-10-27

- General improvements in preparation for battle move animations.

## [0.0.76.0] - 2026-10-26

- General improvements in preparation for text that switches fonts mid-line.

## [0.0.75.0] - 2026-10-26

- General improvements in preparation for trainers using items in battle.

## [0.0.74.0] - 2026-10-26

- Mom now turns to face you when you start her dialogue.
- Corrected the loudness of the Game Boy sound channels against sampled instruments.
- General improvements to how your lead Pokémon is tracked between the field and battle.

## [0.0.73.0] - 2026-10-26

- General improvements in preparation for Pokémon cries extracted from your ROM.

## [0.0.72.0] - 2026-10-26

- General improvements in preparation for button icons in dialogue.

## [0.0.71.0] - 2026-10-24

- Trainers who spot you on Route 103 now walk up and challenge you before the battle starts.

## [0.0.70.0] - 2026-10-24

- General improvements in preparation for map characters that move and turn.

## [0.0.69.0] - 2026-10-24

- General improvements in preparation for the Bag screen in the field and in battle.

## [0.0.68.0] - 2026-10-23

- Improved which interaction is chosen when an NPC, sign, or map tile is in front of you.
- Added battle support for sleep, and improved wild encounters affected by Cute Charm and Synchronize.
- Various save, graphics, and audio bugs fixed.

## [0.0.67.0] - 2026-10-22

- General improvements in preparation for Brendan and May's opening portraits.
- Improved save-file handling on Windows.

## [0.0.66.0] - 2026-10-22

- Added support for importing starter-selection graphics from your ROM.
- Improved party handling after losing a battle.
- General improvements in preparation for opening scenes and map characters.

## [0.0.65.0] - 2026-10-21

- Improved how opposing trainers evaluate stat-changing moves.
- Various dialogue spacing, save, and audio bugs fixed.

## [0.0.64.0] - 2026-10-20

- General improvements in preparation for importing battle animations from your ROM.
- Improved audio resampling.

## [0.0.63.0] - 2026-10-20

- General improvements in preparation for starter-selection graphics.
- Input now respects the saved button mode.
- Various menu, battle, audio, and save bugs fixed.

## [0.0.62.0] - 2026-10-19

- Improved how songs share music playback.
- Added support for more weather-related ability effects when Pokémon enter battle.
- Fixed a blank-window problem on Wayland and various options, movement, and graphics bugs.

## [0.0.61.0] - 2026-10-19

- General improvements to preparing game data from the supported game version.

## [0.0.60.0] - 2026-10-19

- The opening screen now updates throughout a fade.
- Improved Serene Grace's effect on confusion chances.

## [0.0.59.0] - 2026-10-18

- General improvements in preparation for Pokémon cries.

## [0.0.58.0] - 2026-10-18

- General improvements in preparation for changing game options.
- Improved contact abilities, Plus and Minus, and Deoxys's Speed Forme.
- Various opening-scene, movement, and audio bugs fixed.

## [0.0.57.0] - 2026-10-17

- General improvements in preparation for displaying starter Pokémon in battle.

## [0.0.56.0] - 2026-10-17

- General improvements in preparation for importing Bag graphics from your ROM.

## [0.0.55.0] - 2026-10-17

- General improvements in preparation for selecting items from the Bag.

## [0.0.54.0] - 2026-10-17

- General improvements in preparation for entering names.
- Improved Rough Skin and several abilities that take effect when a Pokémon enters battle.
- Various text, timing, and trainer-decision bugs fixed.

## [0.0.53.0] - 2026-10-16

- General improvements in preparation for battle animations and Bag graphics.

## [0.0.52.0] - 2026-10-16

- General improvements in preparation for battle text boxes and menus.

## [0.0.51.0] - 2026-10-16

- Added battle support for Volt Absorb, Water Absorb, and Flash Fire.

## [0.0.50.0] - 2026-10-16

- Improved how opposing trainers evaluate status moves.
- Improved Truant and Intimidate behaviour, with various audio and graphics bugs fixed.

## [0.0.49.0] - 2026-10-15

- Added support for forced slipping on map tiles.
- Improved confusion, contact abilities, Thick Fat, trainer decisions, and several other battle rules.
- Various menu, movement, save, graphics, audio, and ROM import bugs fixed.

## [0.0.48.0] - 2026-10-07

- Added the movement sequence for bumping into a wall.
- Improved fades that affect selected groups of colours.
- Various save and general bugs fixed.

## [0.0.47.0] - 2026-10-06

- Hold B to run where running is permitted.
- Various NPC interaction, save, and audio bugs fixed.

## [0.0.46.0] - 2026-10-05

- New games now retain the selected player gender.
- Improved interactions with map tiles and NPC placement after continuing a save.
- Various movement, battle, audio, and save bugs fixed.

## [0.0.45.0] - 2026-10-02

- Improved save storage to read and write all fourteen sections of the game's save data.

## [0.0.44.0] - 2026-10-01

- Continuing certain saves now uses their recorded return location.
- Fixed overlapping sprite order, saved player elevation, and trainer alert timing.

## [0.0.43.0] - 2026-09-30

- Added support for forced walking and sliding across map tiles.
- Improved NPC state during map visits and how fade colours combine on screen.

## [0.0.42.0] - 2026-09-29

- Added confusion from moves and their secondary effects.
- Fixed message-box colours and various audio and import bugs.

## [0.0.41.0] - 2026-09-28

- Added support for sending out a usable reserve Pokémon after the active Pokémon faints in a trainer battle.
- Improved battles where both sides use a move.

## [0.0.40.0] - 2026-09-28

- Opening transitions now wait for their fade to finish before advancing.

## [0.0.39.0] - 2026-09-28

- Confused Pokémon can now hurt themselves.
- Trainer dialogue now respects the saved text-speed option.

## [0.0.38.0] - 2026-09-27

- Added support for a Pokémon's confusion state in battle.
- Dialogue now respects the saved text-speed option.
- Various NPC, text, save, audio, and display bugs fixed.

## [0.0.37.0] - 2026-09-26

- Added support for the game's palette fades.

## [0.0.36.0] - 2026-09-26

- Improved music playback and the sound at the end of samples.
- Improved wild encounters involving trapping abilities.
- Various import and general bugs fixed.

## [0.0.35.0] - 2026-09-25

- Synchronize can now reflect poisoning.
- Various movement, visual effects, and import bugs fixed.

## [0.0.34.0] - 2026-09-24

- Added support for sending out a usable reserve Pokémon after the active Pokémon faints in a wild battle.

## [0.0.33.0] - 2026-09-24

- Shed Skin can now cure a Pokémon's status at the end of a turn.

## [0.0.32.0] - 2026-09-24

- Improved audio playback timing and the handling of music as it finishes.
- New games preserve existing options, and save confirmation better matches the original timing.
- Various battle, text, display, and ROM import bugs fixed.

## [0.0.31.0] - 2026-09-20

- Added downloadable nightly builds for Linux and Windows.
- More abilities now affect battles, including Levitate, Wonder Guard, Pressure, Guts, Marvel Scale, Compound Eyes, Hustle, and Synchronize.
- Various movement, trainer, save, and audio bugs fixed.

## [0.0.30.0] - 2026-09-11

- Added poisoning from move effects and poison damage at the end of a turn.
- Improved the resting camera position and window redraws.
- Various save, menu, audio, and display bugs fixed.

## [0.0.29.0] - 2026-09-08

- Import a supported Emerald ROM to prepare the game's assets locally.
- Continuing a save now sends out the first usable party member.
- Various dialogue, save, battle, and audio bugs fixed.

## [0.0.28.0] - 2026-09-06

- Paralysis now affects battle turns.
- Improved Pokémon stat growth after battles, and corrected Shedinja's HP.
- Various save, text, audio, and display bugs fixed.

## [0.0.27.0] - 2026-08-26

- Improved the sequence when a trainer spots and approaches you.
- Various battle, save, dialogue, colour, and audio bugs fixed.

## [0.0.26.0] - 2026-08-21

- Pokémon retain PP Up bonuses when learning moves, and a full moveset can prompt for a replacement.

## [0.0.25.0] - 2026-08-21

- Added battle support for draining, fixed-damage, and multi-hit moves.

## [0.0.24.0] - 2026-08-20

- More stat-changing moves and Clear Body now follow the original battle rules.
- Improved which sprites remain visible in crowded scenes.

## [0.0.23.0] - 2026-08-19

- Improved music when too many notes compete to play at once.
- The in-game menu remembers its cursor position, and trainer wins award prize money.

## [0.0.22.0] - 2026-08-17

- Clarified that the planned full release covers the complete single-player game. Gameplay is unchanged.

## [0.0.21.0] - 2026-08-16

- Added early support for trainers spotting you on Route 103; their battle handoff remains incomplete.

## [0.0.20.0] - 2026-08-16

- The first rescue battle now leads into healing, story progress, and the return to Professor Birch's lab.

## [0.0.19.0] - 2026-08-16

- NPC positions in Oldale Town now respond to story progress.
- Various audio and display bugs fixed.

## [0.0.18.0] - 2026-08-15

- Losing a battle now heals your party, halves your money, and returns you home.

## [0.0.17.0] - 2026-08-15

- Added background NPCs in Oldale Town and on Route 103.

## [0.0.16.0] - 2026-08-14

- See neighbouring map tiles across connected map edges.

## [0.0.15.0] - 2026-08-14

- Added support for learning moves when a Pokémon gains a level in battle.

## [0.0.14.0] - 2026-08-14

- Reach the rival battle on Route 103 through the overworld.
- Fixed the in-game menu's colours and Route 101 progress after continuing a save.

## [0.0.13.0] - 2026-08-12

- Added support for the rival's early trainer-battle rules and team.

## [0.0.12.0] - 2026-08-12

- General improvements to checks covering the journey from startup to the first battle.

## [0.0.11.0] - 2026-08-11

- Title-screen music now plays continuously, with improved reverb.

## [0.0.10.0] - 2026-08-11

- Save from the in-game menu, preserving your party and the direction you were facing.

## [0.0.9.0] - 2026-08-10

- General improvements to automated checks for visual and gameplay errors.

## [0.0.8.0] - 2026-08-10

- Save progress to disk and resume it with Continue from the main menu.

## [0.0.7.0] - 2026-08-09

- Entering Route 101 can now trigger Professor Birch's rescue and the first battle.

## [0.0.6.0] - 2026-08-09

- General improvements to checks for visual errors on the title screen and main menu.

## [0.0.5.0] - 2026-08-08

- Added support for constructing and running the scripted first battle.

## [0.0.4.0] - 2026-08-07

- Improved movement around the bedroom bed and tiles that block movement from particular directions.

## [0.0.3.0] - 2026-08-07

- Improved the special battle rules for the first Route 101 encounter.

## [0.0.2.0] - 2026-08-07

- The new-game menu more closely matches Emerald.
- Fixed NPCs drifting out of place while the camera moves.

## [0.0.1.0] - 2026-08-06

- Encounter wild Pokémon while walking through grass and play an early wild battle.
- Walk between Littleroot Town and Route 101, with animated map tiles and arrow warps.

## [0.0.0.0] - 2026-07-31

- Initial prerelease establishing the repository release path, with an early title screen, new-game introduction, and exploration of the opening area.

[0.0.159.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/00f7bda83ed72f406b7d17699046b136f1f90da5...dev
[0.0.158.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/4b314765a3fc081ca431c92339a9c7ee468ac20f...00f7bda83ed72f406b7d17699046b136f1f90da5
[0.0.157.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/c238ed0b85cc0bcf53045ebd8a6713dc108e12be...4b314765a3fc081ca431c92339a9c7ee468ac20f
[0.0.156.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/4037044347acf229d5f2b735a7447be99f985a66...c238ed0b85cc0bcf53045ebd8a6713dc108e12be
[0.0.155.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/fec6c8aa4c187ba3bccd784ab311eb65c5dbf008...4037044347acf229d5f2b735a7447be99f985a66
[0.0.154.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/b649960cb7514a0b20d0a57beaeaf7b18ec8f904...fec6c8aa4c187ba3bccd784ab311eb65c5dbf008
[0.0.153.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/afb471e434ac866bd9dfc0a5c91678755cefd34a...b649960cb7514a0b20d0a57beaeaf7b18ec8f904
[0.0.152.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/97cac160a512e1fea38eb9d6d025cd017cb27ea1...afb471e434ac866bd9dfc0a5c91678755cefd34a
[0.0.151.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/50b6eb26653a4e637e92a6367dc8ddf8693c1e75...97cac160a512e1fea38eb9d6d025cd017cb27ea1
[0.0.150.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/a1aa090a9aaab18660d4f236a07d731148798f89...50b6eb26653a4e637e92a6367dc8ddf8693c1e75
[0.0.149.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/3fa24cf745f83768e4d14f7773ad30ebf307ab94...a1aa090a9aaab18660d4f236a07d731148798f89
[0.0.148.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/abf5266d43a79838f137342b947c71ca830f87b7...3fa24cf745f83768e4d14f7773ad30ebf307ab94
[0.0.147.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/70716a1449d6563071896a7cb44180f542daeae2...abf5266d43a79838f137342b947c71ca830f87b7
[0.0.146.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/d5cf383bd4fc090f5bcf411248fcced1508e8d8d...dev
[0.0.145.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/d065fce456fcf84399616885376c66d6ca8ea64c...dev
[0.0.144.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/e4071950fffc09a11102ef9f9a020d18bceb1806...dev
[0.0.143.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/554b8126a0a9db6ac4cd4c7c1b2f97e34a1d126c...dev
[0.0.142.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/b3c32a4a9d54b8fb9a5f5987ce0836e113029d55...dev
[0.0.141.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/ca9e7b40b003094ffe20f40b304439c4eb92634a...dev
[0.0.140.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/05a2c78f28fabc7418016221f93f70db6a1c01d8...dev
[0.0.137.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/57283ac35b0dc473f4019d9c8b860647c772b6c5...dev
[0.0.136.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/d4e145cf37a5628e52a59eccb3092d8cd73d5c46...57283ac35b0dc473f4019d9c8b860647c772b6c5
[0.0.135.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/1f45ccd281cb57bec4574de8de41951f795ba93a...d4e145cf37a5628e52a59eccb3092d8cd73d5c46
[0.0.134.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/473a985a6cb0005f1dc7c040ecebacbe9e2ddbe9...1f45ccd281cb57bec4574de8de41951f795ba93a
[0.0.133.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/cf1c98ca6dcac712c6f6bf5ec58ee171a506dfee...473a985a6cb0005f1dc7c040ecebacbe9e2ddbe9
[0.0.132.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/24594ecbe4716bc05f0c10ea5bf7715160d5b34d...cf1c98ca6dcac712c6f6bf5ec58ee171a506dfee
[0.0.131.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/a642ed4922f3fa4dfa33a3d66cab3a1da0ba9504...24594ecbe4716bc05f0c10ea5bf7715160d5b34d
[0.0.130.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/6c733d974ef75a1c3d382566984ff3280d90ed4b...a642ed4922f3fa4dfa33a3d66cab3a1da0ba9504
[0.0.129.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/cc9707c09537b764fd10c3a41aaf0edfb534d65c...6c733d974ef75a1c3d382566984ff3280d90ed4b
[0.0.128.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/9e1f2ea174fb045d934c3c32fd60501b838ee75f...cc9707c09537b764fd10c3a41aaf0edfb534d65c
[0.0.127.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/fa501fbcd7d90de6e1d970d041ff3b5278adac57...9e1f2ea174fb045d934c3c32fd60501b838ee75f
[0.0.126.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/c0cb698365891c5b54d49843e672e5f9b9a088eb...fa501fbcd7d90de6e1d970d041ff3b5278adac57
[0.0.125.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/685d7358aa2372042630ee889f0e731c324296d4...c0cb698365891c5b54d49843e672e5f9b9a088eb
[0.0.124.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/cb63d96e6399c057df86b5e103ad985c772f1d55...685d7358aa2372042630ee889f0e731c324296d4
[0.0.123.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/5bc427b52affc7926f5ef151a6c8f61aea0399a6...cb63d96e6399c057df86b5e103ad985c772f1d55
[0.0.122.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/b97228fd8ec88b037fa676694630a9af1640a005...5bc427b52affc7926f5ef151a6c8f61aea0399a6
[0.0.121.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/cf410482c663a1f400e85eeb33694f955affcd51...b97228fd8ec88b037fa676694630a9af1640a005
[0.0.120.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/47bacf705e7ccb11572430d8d37990d60e44d755...cf410482c663a1f400e85eeb33694f955affcd51
[0.0.119.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/47e3a59acdd5f80298672b76a54e129f0c92363e...47bacf705e7ccb11572430d8d37990d60e44d755
[0.0.118.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/560f5c7137223b8e22ee1181afafcb47cd4b6312...47e3a59acdd5f80298672b76a54e129f0c92363e
[0.0.117.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/3196e94c2fec319d17c718653ac20fbe9fe8f289...560f5c7137223b8e22ee1181afafcb47cd4b6312
[0.0.116.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/0d50ced5328e0baead9be1f45e4884cff1a95a9f...3196e94c2fec319d17c718653ac20fbe9fe8f289
[0.0.115.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/2bbf966619c27568282a1b7f3ea6042e21cdb9d4...0d50ced5328e0baead9be1f45e4884cff1a95a9f
[0.0.114.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/e9411c4552d44eaa0ba4de2e094a9a698a4f1a70...2bbf966619c27568282a1b7f3ea6042e21cdb9d4
[0.0.113.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/745f5d84af92745358a4585851882912e4bdf181...e9411c4552d44eaa0ba4de2e094a9a698a4f1a70
[0.0.112.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/94c3b60a64c924ff98afbd4a1e74482c989d1526...8cc509c0cc722ad0084591f37301d43c7d047498
[0.0.111.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/f3a34deb7b9cde4f76a9f4f2f7d6246e70efaacf...94c3b60a64c924ff98afbd4a1e74482c989d1526
[0.0.110.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/135a76b5a52a6ec5c09e647165efef13231591f5...f3a34deb7b9cde4f76a9f4f2f7d6246e70efaacf
[0.0.109.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/5a1d6f424ac58f94d78c02d69fd57ee566dfcb01...135a76b5a52a6ec5c09e647165efef13231591f5
[0.0.108.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/b25f65f8c8160f6d72ba14737ae973673792994d...5a1d6f424ac58f94d78c02d69fd57ee566dfcb01
[0.0.107.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/d7b94057f9b6ae26200a5e7b8fc25ac525ce7e62...b25f65f8c8160f6d72ba14737ae973673792994d
[0.0.106.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/97a5bcc1faeff8a6ef1ea539d52fc05806587766...d7b94057f9b6ae26200a5e7b8fc25ac525ce7e62
[0.0.105.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/8f6bf3245569fa4d8b950ea850552bbc9999eabd...97a5bcc1faeff8a6ef1ea539d52fc05806587766
[0.0.104.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/e88ad8b78d701a396b354fb72944edaaaa12b42e...8f6bf3245569fa4d8b950ea850552bbc9999eabd
[0.0.103.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/edefb469ae667e0f72ace81c6b8e1d4a5bdb656a...e88ad8b78d701a396b354fb72944edaaaa12b42e
[0.0.102.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/2fe05ed008518da4f1bdcd677f063df29c15512b...edefb469ae667e0f72ace81c6b8e1d4a5bdb656a
[0.0.101.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/2d7d2cb92c6d6063bccd23184bd166e4d6cc1394...2fe05ed008518da4f1bdcd677f063df29c15512b
[0.0.100.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/55e109fcfc69d2560f9893324e704aec1b9d84bb...2d7d2cb92c6d6063bccd23184bd166e4d6cc1394
[0.0.99.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/5e349caf800aa892d029bf3f121f00e5fcfb11b3...55e109fcfc69d2560f9893324e704aec1b9d84bb
[0.0.98.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/6872c03dbdd60dfd8998f990bf26b30208724363...5e349caf800aa892d029bf3f121f00e5fcfb11b3
[0.0.97.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/bef9d280134cd25448aaae14fa68575a038c6e7c...6872c03dbdd60dfd8998f990bf26b30208724363
[0.0.96.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/63c4acad9535bc7ef3458c4f1417ca6d654f44c9...bef9d280134cd25448aaae14fa68575a038c6e7c
[0.0.95.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/04a9f5cbecfca3c393094fbc900a96295b0582aa...63c4acad9535bc7ef3458c4f1417ca6d654f44c9
[0.0.94.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/3d9b8b80ad02a7faf656a6e6fa21619b4e5f41b2...04a9f5cbecfca3c393094fbc900a96295b0582aa
[0.0.93.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/c75ca4daa0cae329f64c264c0432db2fdb0c1087...3d9b8b80ad02a7faf656a6e6fa21619b4e5f41b2
[0.0.92.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/8117cf3e5cccc1112da77949f6d9001410b7f9fd...c75ca4daa0cae329f64c264c0432db2fdb0c1087
[0.0.91.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/ab04a3a6d177430073b49cbbe73768b1bb9225ec...8117cf3e5cccc1112da77949f6d9001410b7f9fd
[0.0.90.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/15769320877d041ed09e6b1afd1ccac7bf877cc9...ab04a3a6d177430073b49cbbe73768b1bb9225ec
[0.0.89.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/6f73b1201b71784582b1c979e9d76cb022abbef6...15769320877d041ed09e6b1afd1ccac7bf877cc9
[0.0.88.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/430ab507b37601248d2c5aa4ad86ebb0838d824c...6f73b1201b71784582b1c979e9d76cb022abbef6
[0.0.87.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/93654e4a9ec194b71d1e7bbd261a8853976567f6...430ab507b37601248d2c5aa4ad86ebb0838d824c
[0.0.86.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/356953c4e5f81486e29332ddc619f92197be714c...93654e4a9ec194b71d1e7bbd261a8853976567f6
[0.0.85.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/f8b898c347008d4fe0b0de110644b684c52e4808...356953c4e5f81486e29332ddc619f92197be714c
[0.0.84.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/86a3bf584936f2e61d6b7f04590526afb7fced4a...f8b898c347008d4fe0b0de110644b684c52e4808
[0.0.83.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/5f95606fc87e5a6ed148063bbb1ff44d2f8c234a...86a3bf584936f2e61d6b7f04590526afb7fced4a
[0.0.82.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/91908af79c336519262ccf09e582f2e474451261...5f95606fc87e5a6ed148063bbb1ff44d2f8c234a
[0.0.81.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/617c52d7a6314c124c872023c981306e38f5a390...91908af79c336519262ccf09e582f2e474451261
[0.0.80.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/efade96474fdd159720868bc3d02d1da416f5819...617c52d7a6314c124c872023c981306e38f5a390
[0.0.79.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/d828e8ae72b532a2de0148cbf62942cd0805b7ec...efade96474fdd159720868bc3d02d1da416f5819
[0.0.78.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/7bb89a891a17166542bca78a24db79325000dae9...d828e8ae72b532a2de0148cbf62942cd0805b7ec
[0.0.77.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/1bd4a0c1485db83589e2cf761f83c6c9cd37c2c6...7bb89a891a17166542bca78a24db79325000dae9
[0.0.76.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/42b847579ee1ed8368ccf8fb64f932a7c9bd82f3...1bd4a0c1485db83589e2cf761f83c6c9cd37c2c6
[0.0.75.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/36af396e97b06960838320cc158b442431b44783...42b847579ee1ed8368ccf8fb64f932a7c9bd82f3
[0.0.74.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/98ba10237970a6e9de877ced16b1b223190090f0...36af396e97b06960838320cc158b442431b44783
[0.0.73.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/8cee32b52a7ce45be4aa91b373848039a0cccd6d...98ba10237970a6e9de877ced16b1b223190090f0
[0.0.72.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/dd1f5200aa09f2fd14fa5aa18b4dbd0c4a03fb3e...8cee32b52a7ce45be4aa91b373848039a0cccd6d
[0.0.71.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/ce0fd44c695f1ac523fc958f4401607339397c5b...dd1f5200aa09f2fd14fa5aa18b4dbd0c4a03fb3e
[0.0.70.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/ddd60e3efb8065b0d2a4606dbf63545b51174497...dev
[0.0.69.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/eb737282b387d993825d6b0582e39de77b682582...ddd60e3efb8065b0d2a4606dbf63545b51174497
[0.0.68.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/974ece58d7d8a70dbaa7afe7f1b00923037faa59...eb737282b387d993825d6b0582e39de77b682582
[0.0.67.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/f028fc93e4a2205470d2f46150abdc28d4bd5428...974ece58d7d8a70dbaa7afe7f1b00923037faa59
[0.0.66.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/ce8db9b88a3ce8b0357ad2954ed8f7cbe9a2b3ea...f028fc93e4a2205470d2f46150abdc28d4bd5428
[0.0.65.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/f57b070753e6b4f06431c7c2bef45957888ffd53...ce8db9b88a3ce8b0357ad2954ed8f7cbe9a2b3ea
[0.0.64.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/251a20722615c9b6f7c1dcff9ddb421b8ce5dc92...f57b070753e6b4f06431c7c2bef45957888ffd53
[0.0.63.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/b24027d38bd8c752b728246c7643de43c23ab154...251a20722615c9b6f7c1dcff9ddb421b8ce5dc92
[0.0.62.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/f832883ac3313e67be92e401278114074b4552df...b24027d38bd8c752b728246c7643de43c23ab154
[0.0.61.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/21e809ea3da6486f9b38e6e52213e3bca7dadb5e...f832883ac3313e67be92e401278114074b4552df
[0.0.60.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/b08eea15c330b4e899d0ca81263221f914acd33f...21e809ea3da6486f9b38e6e52213e3bca7dadb5e
[0.0.59.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/5bd2728a39f3f391edd44c6c120e5c85de428e72...b08eea15c330b4e899d0ca81263221f914acd33f
[0.0.58.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/878398fe22ddc7a2c6581c8e7c0f1f4f062baaaf...5bd2728a39f3f391edd44c6c120e5c85de428e72
[0.0.57.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/dbf258356e7d3ddc20b1617387f389c84ca94fad...878398fe22ddc7a2c6581c8e7c0f1f4f062baaaf
[0.0.56.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/d423609f2bf55105951b85d2c46721a1a1483083...dbf258356e7d3ddc20b1617387f389c84ca94fad
[0.0.55.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/06c884a07aa53228cc6926f021f1f4f2b17a7a43...d423609f2bf55105951b85d2c46721a1a1483083
[0.0.54.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/5064d9c7290ad479cb9054deeb42d499ca57e1cc...06c884a07aa53228cc6926f021f1f4f2b17a7a43
[0.0.53.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/fdf4ea545674143c04a9ebed0d79b1f02933c27a...5064d9c7290ad479cb9054deeb42d499ca57e1cc
[0.0.52.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/a836cad3fc8394d03d527a91b40c1b85f11f97d9...fdf4ea545674143c04a9ebed0d79b1f02933c27a
[0.0.51.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/f5d2edf5dc7825095c60dcb6a5579e67574ab7a8...a836cad3fc8394d03d527a91b40c1b85f11f97d9
[0.0.50.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/26348b3725c5568e8b257439345423de98a83890...f5d2edf5dc7825095c60dcb6a5579e67574ab7a8
[0.0.49.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/48b80ec95d753fc7b0d8dcec776370394ea079d6...26348b3725c5568e8b257439345423de98a83890
[0.0.48.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/f9c8c069007ef3225fb38456380338ea16f96caf...48b80ec95d753fc7b0d8dcec776370394ea079d6
[0.0.47.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/8609769394c05ed0392c37c2f72b23d163e3a431...f9c8c069007ef3225fb38456380338ea16f96caf
[0.0.46.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/1f7746d5ddea925ffb8fa52e8abb93f78eae8002...8609769394c05ed0392c37c2f72b23d163e3a431
[0.0.45.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/80cc4faa023ee0bd59df20abcdda08be3614e7e8...1f7746d5ddea925ffb8fa52e8abb93f78eae8002
[0.0.44.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/c25fa4e769ee0b7e47135d14b695748fe8a280cd...80cc4faa023ee0bd59df20abcdda08be3614e7e8
[0.0.43.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/00acd546022d8aec787f819fd170977fccc66366...c25fa4e769ee0b7e47135d14b695748fe8a280cd
[0.0.42.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/34071c15c56e5bf3dc11f6ebb601e42bc04f3953...00acd546022d8aec787f819fd170977fccc66366
[0.0.41.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/46b585be29f169b0e4908110f246cf9ee900206c...34071c15c56e5bf3dc11f6ebb601e42bc04f3953
[0.0.40.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/f137a717eeda5cd7b406638c499c6ccd8a740800...46b585be29f169b0e4908110f246cf9ee900206c
[0.0.39.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/d144135a2c4721021a6963b5d69748a40d55e9a4...f137a717eeda5cd7b406638c499c6ccd8a740800
[0.0.38.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/35f076b34ba80aa5773a409e57fb63488cd6bc37...d144135a2c4721021a6963b5d69748a40d55e9a4
[0.0.37.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/69f8171d6329c36ff45363ba6225231fcbe8a43e...35f076b34ba80aa5773a409e57fb63488cd6bc37
[0.0.36.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/4bf3235f1ed8aa191e9331ead85d9ae51285dcdc...69f8171d6329c36ff45363ba6225231fcbe8a43e
[0.0.35.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/20d93c2a84cb8e49d659b7ddbcdaa13933e01997...4bf3235f1ed8aa191e9331ead85d9ae51285dcdc
[0.0.34.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/c08493a9d0aede14ef4a9281beb6a2e447095ffb...20d93c2a84cb8e49d659b7ddbcdaa13933e01997
[0.0.33.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/ff9f7f35642d2349c3872d64374b7d082cba6cf0...c08493a9d0aede14ef4a9281beb6a2e447095ffb
[0.0.32.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/39cbc3045b2e24b9aa6fe17db7c9aea8d82bf941...ff9f7f35642d2349c3872d64374b7d082cba6cf0
[0.0.31.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/b612195d763a4b13d0868d630a25d9fadc215a7a...39cbc3045b2e24b9aa6fe17db7c9aea8d82bf941
[0.0.30.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/2528c616999c8c36e2eb12cf647866b342f8924a...b612195d763a4b13d0868d630a25d9fadc215a7a
[0.0.29.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/e36f09dff196281f6db00e68d492c3cb9784af5f...2528c616999c8c36e2eb12cf647866b342f8924a
[0.0.28.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/0fc7dbf844527c6f0d83889d869a6a8a05857336...e36f09dff196281f6db00e68d492c3cb9784af5f
[0.0.27.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/37c91aeccb17aba1986d84fe279b31f2a284d1fc...0fc7dbf844527c6f0d83889d869a6a8a05857336
[0.0.26.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/d5ee4e4a3e40ad89f8f287e3bc5a4c47e3ec96e3...37c91aeccb17aba1986d84fe279b31f2a284d1fc
[0.0.25.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/4f5617109d65b5f9cd764be8f8ba24d4b2afbb2a...d5ee4e4a3e40ad89f8f287e3bc5a4c47e3ec96e3
[0.0.24.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/76a21442ab722b29096894eb9eba73f1673dfc57...4f5617109d65b5f9cd764be8f8ba24d4b2afbb2a
[0.0.23.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/bb14eb59ad4afc3db1eaa0e53448c747773d2c07...76a21442ab722b29096894eb9eba73f1673dfc57
[0.0.22.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/45cd712db226f7780294ec3f782d486b7859c59f...bb14eb59ad4afc3db1eaa0e53448c747773d2c07
[0.0.21.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/aa6742d9fe02aa7686a2243ae59a5c0c91369db3...45cd712db226f7780294ec3f782d486b7859c59f
[0.0.20.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/7bff19d3394eb73276b1b34820eef60d40d0ec1d...aa6742d9fe02aa7686a2243ae59a5c0c91369db3
[0.0.19.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/9c16628e14a935ae003a9aaae059039cec6ce527...7bff19d3394eb73276b1b34820eef60d40d0ec1d
[0.0.18.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/9b0efd751ad5511a19c61dd767c571c55a119da1...9c16628e14a935ae003a9aaae059039cec6ce527
[0.0.17.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/d86ce4dffc0269734cfef173ae23be3920be00cb...9b0efd751ad5511a19c61dd767c571c55a119da1
[0.0.16.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/21fd2e3812e5ac65633959f6e48235b7c906d142...d86ce4dffc0269734cfef173ae23be3920be00cb
[0.0.15.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/acdc07745460024a82880fa0bdbf74f533ca4aae...21fd2e3812e5ac65633959f6e48235b7c906d142
[0.0.14.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/06ab17e3e72c9a1583545c37cb290f91fa08504f...acdc07745460024a82880fa0bdbf74f533ca4aae
[0.0.13.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/5a6e07f66847ed18f1dbe719abc37940d6415d85...06ab17e3e72c9a1583545c37cb290f91fa08504f
[0.0.12.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/b7d93c6abc1dd91f4bd7a8e8cf72ef0cbe835ce8...5a6e07f66847ed18f1dbe719abc37940d6415d85
[0.0.11.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/8a9cf466ec7b9882710d9ae564c8ae8018496fd6...b7d93c6abc1dd91f4bd7a8e8cf72ef0cbe835ce8
[0.0.10.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/61b133853420987665cc2e9b3da19df106a74b5d...8a9cf466ec7b9882710d9ae564c8ae8018496fd6
[0.0.9.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/1373a5ceeba801f601803b1a3743413ec17a5018...61b133853420987665cc2e9b3da19df106a74b5d
[0.0.8.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/0c92c4a2d3b3da49313c458fce328a7c7af52ec2...1373a5ceeba801f601803b1a3743413ec17a5018
[0.0.7.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/66a233e0f078a9048ec9b541dd107a71a6003b7e...0c92c4a2d3b3da49313c458fce328a7c7af52ec2
[0.0.6.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/950f93772def796a1b94620ac46618613fffcc35...66a233e0f078a9048ec9b541dd107a71a6003b7e
[0.0.5.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/e5b3784292ec3956389aab1dea5327d2d45ff947...950f93772def796a1b94620ac46618613fffcc35
[0.0.4.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/c8cded18d490b493e33698e2907897b643d8a2e6...e5b3784292ec3956389aab1dea5327d2d45ff947
[0.0.3.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/5cfb784901707edf9063233c2bc9fc4f6cb3a17d...c8cded18d490b493e33698e2907897b643d8a2e6
[0.0.2.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/068b6dd02eda17d0b917c7f032a28f215557e124...5cfb784901707edf9063233c2bc9fc4f6cb3a17d
[0.0.1.0]: https://github.com/LunchBox951/pokeemerald-rs/compare/v0.0.0.0...068b6dd02eda17d0b917c7f032a28f215557e124
[0.0.0.0]: https://github.com/LunchBox951/pokeemerald-rs/releases/tag/v0.0.0.0
