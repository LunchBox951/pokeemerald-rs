//! `STRINGID_*` values for the messages this layer selects
//! (`include/constants/battle_string_ids.h`).

pub(super) const PKMNGAINEDEXP: u16 = 13;
pub(super) const PKMNGREWTOLV: u16 = 14;
pub(super) const PKMNLEARNEDMOVE: u16 = 15;
pub(super) const TRYTOLEARNMOVE1: u16 = 16;
pub(super) const TRYTOLEARNMOVE2: u16 = 17;
pub(super) const TRYTOLEARNMOVE3: u16 = 18;
pub(super) const PKMNFORGOTMOVE: u16 = 19;
pub(super) const STOPLEARNINGMOVE: u16 = 20;
pub(super) const DIDNOTLEARNMOVE: u16 = 21;
pub(super) const ATTACKMISSED: u16 = 23;
pub(super) const AVOIDEDDAMAGE: u16 = 26;
pub(super) const ITDOESNTAFFECT: u16 = 27;
pub(super) const TARGETFAINTED: u16 = 29;
pub(super) const PLAYERGOTMONEY: u16 = 30;
pub(super) const PLAYERWHITEOUT: u16 = 31;
pub(super) const PLAYERWHITEOUT2: u16 = 32;
pub(super) const HITXTIMES: u16 = 34;
pub(super) const PKMNFELLASLEEP: u16 = 35;
pub(super) const PKMNMADESLEEP: u16 = 36;
pub(super) const PKMNALREADYASLEEP: u16 = 37;
pub(super) const PKMNWASPOISONED: u16 = 40;
pub(super) const PKMNPOISONEDBY: u16 = 41;
pub(super) const PKMNHURTBYPOISON: u16 = 42;
pub(super) const PKMNALREADYPOISONED: u16 = 43;
pub(super) const PKMNENERGYDRAINED: u16 = 45;
pub(super) const PKMNREGAINEDHEALTH: u16 = 75;
pub(super) const PKMNHPFULL: u16 = 76;
pub(super) const PKMNWASBURNED: u16 = 46;
pub(super) const PKMNBURNEDBY: u16 = 47;
pub(super) const PKMNHURTBYBURN: u16 = 48;
/// `STRINGID_PKMNSXPREVENTSBURNS` (`include/constants/battle_string_ids.h:305`).
pub(super) const PKMNSXPREVENTSBURNS: u16 = 305;
/// `STRINGID_PKMNALREADYHASBURN` (`include/constants/battle_string_ids.h:348`).
pub(super) const PKMNALREADYHASBURN: u16 = 348;
pub(super) const PKMNISFROZEN: u16 = 51;
pub(super) const PKMNWASDEFROSTED: u16 = 52;
pub(super) const PKMNWASDEFROSTED2: u16 = 53;
pub(super) const PKMNWASDEFROSTEDBY: u16 = 54;
pub(super) const PKMNWASPARALYZED: u16 = 55;
pub(super) const PKMNWASPARALYZEDBY: u16 = 56;
pub(super) const PKMNISPARALYZED: u16 = 57;
pub(super) const PKMNISALREADYPARALYZED: u16 = 58;
/// `STRINGID_PKMNHEALEDPARALYSIS`, which names the defender
/// (`src/battle_message.c:108`).
pub(super) const PKMNHEALEDPARALYSIS: u16 = 59;
pub(super) const STATSWONTINCREASE: u16 = 61;
pub(super) const STATSWONTDECREASE: u16 = 62;
/// `STRINGID_STATSWONTDECREASE2`: the defender's stats cannot fall further, the
/// line `BattleScript_CantLowerMultipleStats` prints for Tickle
/// (`src/battle_message.c:310`, `:856`).
pub(super) const STATSWONTDECREASE2: u16 = 349;
pub(super) const PKMNISCONFUSED: u16 = 65;
pub(super) const PKMNHEALEDCONFUSION: u16 = 66;
pub(super) const PKMNWASCONFUSED: u16 = 67;
pub(super) const PKMNALREADYCONFUSED: u16 = 68;
pub(super) const PKMNCHANGEDTYPE: u16 = 73;
pub(super) const PKMNFLINCHED: u16 = 74;
pub(super) const PKMNGETTINGPUMPED: u16 = 99;
pub(super) const PKMNHITWITHRECOIL: u16 = 100;
pub(super) const PKMNSEEDED: u16 = 104;
pub(super) const PKMNFELLINLOVE: u16 = 69;
pub(super) const PKMNINLOVE: u16 = 70;
pub(super) const PKMNIMMOBILIZEDBYLOVE: u16 = 71;
pub(super) const PKMNEVADEDATTACK: u16 = 105;
pub(super) const PKMNSAPPEDBYLEECHSEED: u16 = 106;
pub(super) const PKMNFASTASLEEP: u16 = 107;
pub(super) const PKMNWOKEUP: u16 = 108;
pub(super) const PKMNRAISEDSPEED: u16 = 194;
pub(super) const PKMNWASMADEDROWSY: u16 = 182;
pub(super) const PKMNRESTOREDHPUSING: u16 = 197;
pub(super) const PKMNPREVENTSROMANCEWITH: u16 = 200;
pub(super) const PKMNPREVENTSPARALYSISWITH: u16 = 199;
pub(super) const PKMNCHANGEDTYPEWITH: u16 = 198;
pub(super) const PKMNPREVENTSPOISONINGWITH: u16 = 201;
pub(super) const PKMNPREVENTSCONFUSIONWITH: u16 = 202;
pub(super) const PKMNRAISEDFIREPOWERWITH: u16 = 203;
pub(super) const PKMNPREVENTSSTATLOSSWITH: u16 = 206;
pub(super) const PKMNHURTSWITH: u16 = 207;
pub(super) const PKMNTRACED: u16 = 208;
pub(super) const STATSHARPLY: u16 = 209;
pub(super) const STATROSE: u16 = 210;
pub(super) const STATHARSHLY: u16 = 211;
pub(super) const STATFELL: u16 = 212;
pub(super) const ATTACKERSSTATROSE: u16 = 213;
pub(super) const ATTACKERSSTATFELL: u16 = 215;
pub(super) const DEFENDERSSTATFELL: u16 = 216;
pub(super) const CRITICALHIT: u16 = 217;
pub(super) const NOTVERYEFFECTIVE: u16 = 221;
pub(super) const SUPEREFFECTIVE: u16 = 222;
pub(super) const PKMNCHARGINGPOWER: u16 = 165;
/// `STRINGID_PKMNCOPIEDSTATCHANGES`: the user copied the target's stat
/// changes (`include/constants/battle_string_ids.h:156`).
pub(super) const PKMNCOPIEDSTATCHANGES: u16 = 156;
/// `STRINGID_PKMNREDUCEDPP`: the target's move lost PP
/// (`include/constants/battle_string_ids.h:141`).
pub(super) const PKMNREDUCEDPP: u16 = 141;
pub(super) const PKMNIDENTIFIED: u16 = 150;
/// `STRINGID_PKMNSTATUSNORMAL`: the user's status returned to normal.
pub(super) const PKMNSTATUSNORMAL: u16 = 167;
/// `STRINGID_SHAREDPAIN`: Pain Split's closing line, with no placeholder
/// (`include/constants/battle_string_ids.h:252`).
pub(super) const SHAREDPAIN: u16 = 252;
pub(super) const POOF123: u16 = 219;
pub(super) const ANDELLIPSIS: u16 = 220;
pub(super) const GOTAWAYSAFELY: u16 = 223;
pub(super) const STATCHANGESGONE: u16 = 249;
pub(super) const WILDPKMNFLED: u16 = 224;
pub(super) const CANTESCAPE: u16 = 226;
pub(super) const BUTNOTHINGHAPPENED: u16 = 228;
pub(super) const BUTITFAILED: u16 = 229;
pub(super) const ITHURTCONFUSION: u16 = 230;
pub(super) const BUTNOPPLEFT: u16 = 256;
pub(super) const PKMNIGNORESASLEEP: u16 = 275;
pub(super) const PKMNIGNOREDORDERS: u16 = 276;
pub(super) const PKMNBEGANTONAP: u16 = 277;
pub(super) const PKMNLOAFING: u16 = 278;
pub(super) const PKMNWONTOBEY: u16 = 279;
pub(super) const PKMNTURNEDAWAY: u16 = 280;
pub(super) const PKMNPRETENDNOTNOTICE: u16 = 281;
pub(super) const PKMNSITEMRESTOREDHEALTH: u16 = 298;
pub(super) const PKMNSXBLOCKSY: u16 = 306;
pub(super) const PKMNSXPREVENTSYLOSS: u16 = 309;
pub(super) const PKMNSTAYEDAWAKEUSING: u16 = 119;
pub(super) const PKMNSXMADEYINEFFECTIVE: u16 = 311;
pub(super) const PKMNSXCUREDYPROBLEM: u16 = 312;
pub(super) const ITSUCKEDLIQUIDOOZE: u16 = 313;
pub(super) const ELECTRICITYWEAKENED: u16 = 315;
pub(super) const PLAYERDEFEATEDTRAINER1: u16 = 321;
pub(super) const PKMNSXINFATUATEDY: u16 = 310;
pub(super) const PKMNSXMADEYUSELESS: u16 = 327;
pub(super) const EMPTYSTRING4: u16 = 329;
pub(super) const ABOOSTED: u16 = 330;
pub(super) const PKMNMAKESGROUNDMISS: u16 = 332;
pub(super) const PKMNFLEDUSING: u16 = 339;
pub(super) const PKMNSXMADEITINEFFECTIVE: u16 = 346;
pub(super) const PKMNSXPREVENTSFLINCHING: u16 = 347;
pub(super) const PKMNSXPREVENTSYSZ: u16 = 355;
pub(super) const PKMNSXHADNOEFFECTONY: u16 = 362;
/// `STRINGID_TRAINER1LOSETEXT`, the first table slot.
pub(super) const TRAINER1LOSETEXT: u16 = 12;
