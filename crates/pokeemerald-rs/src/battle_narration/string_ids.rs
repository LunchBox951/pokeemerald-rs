//! `STRINGID_*` values for the messages this layer selects
//! (`include/constants/battle_string_ids.h`).

/// Declares each ID and lists them all in [`ALL`], so readiness checks every
/// table template this layer can select.
macro_rules! string_ids {
    ($($(#[$doc:meta])* $name:ident = $value:literal;)*) => {
        $($(#[$doc])* pub(super) const $name: u16 = $value;)*
        /// Every table template this layer selects.
        pub(super) const ALL: &[u16] = &[$($name),*];
    };
}

string_ids! {
    PKMNGAINEDEXP = 13;
    PKMNGREWTOLV = 14;
    PKMNLEARNEDMOVE = 15;
    TRYTOLEARNMOVE1 = 16;
    TRYTOLEARNMOVE2 = 17;
    TRYTOLEARNMOVE3 = 18;
    PKMNFORGOTMOVE = 19;
    STOPLEARNINGMOVE = 20;
    DIDNOTLEARNMOVE = 21;
    ATTACKMISSED = 23;
    AVOIDEDDAMAGE = 26;
    ITDOESNTAFFECT = 27;
    TARGETFAINTED = 29;
    PLAYERGOTMONEY = 30;
    PLAYERWHITEOUT = 31;
    PLAYERWHITEOUT2 = 32;
    HITXTIMES = 34;
    PKMNFELLASLEEP = 35;
    PKMNMADESLEEP = 36;
    PKMNALREADYASLEEP = 37;
    PKMNWASPOISONED = 40;
    PKMNPOISONEDBY = 41;
    PKMNHURTBYPOISON = 42;
    PKMNALREADYPOISONED = 43;
    PKMNENERGYDRAINED = 45;
    PKMNREGAINEDHEALTH = 75;
    PKMNHPFULL = 76;
    PKMNWASBURNED = 46;
    PKMNBURNEDBY = 47;
    PKMNHURTBYBURN = 48;
    /// `STRINGID_PKMNSXPREVENTSBURNS` (`include/constants/battle_string_ids.h:305`).
    PKMNSXPREVENTSBURNS = 305;
    /// `STRINGID_PKMNALREADYHASBURN` (`include/constants/battle_string_ids.h:348`).
    PKMNALREADYHASBURN = 348;
    PKMNISFROZEN = 51;
    PKMNWASDEFROSTED = 52;
    PKMNWASDEFROSTED2 = 53;
    PKMNWASDEFROSTEDBY = 54;
    PKMNWASPARALYZED = 55;
    PKMNWASPARALYZEDBY = 56;
    PKMNISPARALYZED = 57;
    PKMNISALREADYPARALYZED = 58;
    /// `STRINGID_PKMNHEALEDPARALYSIS`, which names the defender
    /// (`src/battle_message.c:108`).
    PKMNHEALEDPARALYSIS = 59;
    STATSWONTINCREASE = 61;
    STATSWONTDECREASE = 62;
    /// `STRINGID_STATSWONTDECREASE2`: the defender's stats cannot fall further, the
    /// line `BattleScript_CantLowerMultipleStats` prints for Tickle
    /// (`src/battle_message.c:310`, `:856`).
    STATSWONTDECREASE2 = 349;
    PKMNISCONFUSED = 65;
    PKMNHEALEDCONFUSION = 66;
    PKMNWASCONFUSED = 67;
    PKMNALREADYCONFUSED = 68;
    PKMNFLINCHED = 74;
    PKMNGETTINGPUMPED = 99;
    PKMNHITWITHRECOIL = 100;
    PKMNSEEDED = 104;
    PKMNFELLINLOVE = 69;
    PKMNINLOVE = 70;
    PKMNIMMOBILIZEDBYLOVE = 71;
    PKMNEVADEDATTACK = 105;
    PKMNSAPPEDBYLEECHSEED = 106;
    PKMNFASTASLEEP = 107;
    PKMNWOKEUP = 108;
    PKMNRAISEDSPEED = 194;
    PKMNWASMADEDROWSY = 182;
    PKMNRESTOREDHPUSING = 197;
    PKMNPREVENTSROMANCEWITH = 200;
    PKMNPREVENTSPARALYSISWITH = 199;
    PKMNCHANGEDTYPEWITH = 198;
    PKMNPREVENTSPOISONINGWITH = 201;
    PKMNPREVENTSCONFUSIONWITH = 202;
    PKMNRAISEDFIREPOWERWITH = 203;
    PKMNPREVENTSSTATLOSSWITH = 206;
    PKMNHURTSWITH = 207;
    PKMNTRACED = 208;
    STATSHARPLY = 209;
    STATROSE = 210;
    STATHARSHLY = 211;
    STATFELL = 212;
    ATTACKERSSTATROSE = 213;
    ATTACKERSSTATFELL = 215;
    DEFENDERSSTATFELL = 216;
    CRITICALHIT = 217;
    NOTVERYEFFECTIVE = 221;
    SUPEREFFECTIVE = 222;
    PKMNCHARGINGPOWER = 165;
    /// `STRINGID_PKMNCOPIEDSTATCHANGES`: the user copied the target's stat
    /// changes (`include/constants/battle_string_ids.h:156`).
    PKMNCOPIEDSTATCHANGES = 156;
    /// `STRINGID_PKMNREDUCEDPP`: the target's move lost PP
    /// (`include/constants/battle_string_ids.h:141`).
    PKMNREDUCEDPP = 141;
    PKMNIDENTIFIED = 150;
    /// `STRINGID_PKMNSTATUSNORMAL`: the user's status returned to normal.
    PKMNSTATUSNORMAL = 167;
    /// `STRINGID_SHAREDPAIN`: Pain Split's closing line, with no placeholder
    /// (`include/constants/battle_string_ids.h:252`).
    SHAREDPAIN = 252;
    POOF123 = 219;
    ANDELLIPSIS = 220;
    GOTAWAYSAFELY = 223;
    STATCHANGESGONE = 249;
    WILDPKMNFLED = 224;
    CANTESCAPE = 226;
    BUTNOTHINGHAPPENED = 228;
    BUTITFAILED = 229;
    ITHURTCONFUSION = 230;
    BUTNOPPLEFT = 256;
    PKMNIGNORESASLEEP = 275;
    PKMNIGNOREDORDERS = 276;
    PKMNBEGANTONAP = 277;
    PKMNLOAFING = 278;
    PKMNWONTOBEY = 279;
    PKMNTURNEDAWAY = 280;
    PKMNPRETENDNOTNOTICE = 281;
    PKMNSITEMRESTOREDHEALTH = 298;
    PKMNSXBLOCKSY = 306;
    PKMNSXPREVENTSYLOSS = 309;
    PKMNSTAYEDAWAKEUSING = 119;
    PKMNSXMADEYINEFFECTIVE = 311;
    PKMNSXCUREDYPROBLEM = 312;
    ITSUCKEDLIQUIDOOZE = 313;
    ELECTRICITYWEAKENED = 315;
    PLAYERDEFEATEDTRAINER1 = 321;
    PKMNSXINFATUATEDY = 310;
    PKMNSXMADEYUSELESS = 327;
    EMPTYSTRING4 = 329;
    ABOOSTED = 330;
    PKMNMAKESGROUNDMISS = 332;
    PKMNFLEDUSING = 339;
    PKMNSXMADEITINEFFECTIVE = 346;
    PKMNSXPREVENTSFLINCHING = 347;
    PKMNSXPREVENTSYSZ = 355;
    PKMNSXHADNOEFFECTONY = 362;
    /// `STRINGID_TRAINER1LOSETEXT`, the first table slot.
    TRAINER1LOSETEXT = 12;
}

/// `BufferStringBattle` payloads this layer prints as whole templates, by
/// upstream symbol (`src/battle_message.c:1985`-`:2107`).
pub(super) mod special {
    macro_rules! special_templates {
        ($($name:ident = $symbol:literal;)*) => {
            $(pub(in super::super) const $name: &str = $symbol;)*
            /// Every special template this layer prints.
            pub(in super::super) const ALL: &[&str] = &[$($name),*];
        };
    }

    special_templates! {
        TRAINER1_WANTS_TO_BATTLE = "sText_Trainer1WantsToBattle";
        WILD_PKMN_APPEARED = "sText_WildPkmnAppeared";
        GO_PKMN = "sText_GoPkmn";
        TRAINER1_SENT_OUT_PKMN = "sText_Trainer1SentOutPkmn";
        TRAINER1_SENT_OUT_PKMN2 = "sText_Trainer1SentOutPkmn2";
        GO_PKMN2 = "sText_GoPkmn2";
        DO_IT_PKMN = "sText_DoItPkmn";
        GO_FOR_IT_PKMN = "sText_GoForItPkmn";
        YOUR_FOES_WEAK_GET_EM_PKMN = "sText_YourFoesWeakGetEmPkmn";
        ATTACKER_USED_X = "sText_AttackerUsedX";
    }
}
