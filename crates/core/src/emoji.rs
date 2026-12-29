//! Offline emoji and symbols catalogue for Win+V: Russian & English search and recent history.
use crate::i18n::{russian, tr};
use crate::search::fold;
use serde::{Deserialize, Serialize};

pub const MAX_RECENT: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Smileys,
    Gestures,
    Hearts,
    Nature,
    Objects,
    Symbols,
}

impl Group {
    pub const ALL: [Group; 6] = [
        Group::Smileys,
        Group::Gestures,
        Group::Hearts,
        Group::Nature,
        Group::Objects,
        Group::Symbols,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Group::Smileys => tr("Smileys"),
            Group::Gestures => tr("Gestures"),
            Group::Hearts => tr("Hearts & celebrations"),
            Group::Nature => tr("Nature & food"),
            Group::Objects => tr("Objects & tech"),
            Group::Symbols => tr("Symbols"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub glyph: &'static str,
    pub group: Group,
    pub en: &'static str,
    pub ru: &'static str,
    pub tags: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub title: &'static str,
    pub items: Vec<usize>,
}

/// Recently inserted emojis and symbols, newest first. Stored in `emoji.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recent {
    pub glyphs: Vec<String>,
}

impl Recent {
    /// Record a chosen glyph at the top of recent history, deduplicating and capping length.
    pub fn record(&mut self, glyph: &str) -> bool {
        if !CATALOG.iter().any(|e| e.glyph == glyph) {
            return false;
        }
        self.glyphs.retain(|g| g != glyph);
        self.glyphs.insert(0, glyph.to_string());
        self.glyphs.truncate(MAX_RECENT);
        true
    }

    /// Valid catalog indices for recent glyphs, newest first.
    pub fn indices(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.glyphs.len());
        for g in &self.glyphs {
            if let Some(idx) = CATALOG.iter().position(|e| e.glyph == g) {
                if !out.contains(&idx) {
                    out.push(idx);
                }
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.indices().is_empty()
    }
}

pub fn name(e: &Entry) -> &'static str {
    if russian() { e.ru } else { e.en }
}

const fn e(glyph: &'static str, group: Group, en: &'static str, ru: &'static str, tags: &'static str) -> Entry {
    Entry { glyph, group, en, ru, tags }
}

pub const CATALOG: &[Entry] = &[
    // Smileys
    e("😀", Group::Smileys, "Grinning face", "Улыбка", "smile happy grin радость улыбается весело смайл"),
    e("😃", Group::Smileys, "Happy smile", "Широкая улыбка", "smile happy joy радость веселый смайл"),
    e("😄", Group::Smileys, "Smiling eyes", "Радостный смех", "smile laugh happy смех радость веселье"),
    e("😁", Group::Smileys, "Beaming face", "Сияющая улыбка", "grin teeth happy улыбка зубы рад"),
    e("😆", Group::Smileys, "Laughing", "Хохот", "haha lol laugh смех хаха ржач"),
    e("😅", Group::Smileys, "Nervous laugh", "Неловкий смех", "sweat relief nervous пот неловко фух"),
    e("😂", Group::Smileys, "Tears of joy", "Смех до слёз", "lol lmao cry laugh ржу смешно слезы лол"),
    e("🤣", Group::Smileys, "Rolling laughing", "Катаюсь со смеху", "rofl lol lmao ржака угар смех слезы"),
    e("😊", Group::Smileys, "Blushing smile", "Тёплая улыбка", "blush warm happy cute мило тепло добрый"),
    e("😇", Group::Smileys, "Angel", "Ангел", "halo innocent saint нимб святой добрый"),
    e("🙂", Group::Smileys, "Slight smile", "Лёгкая улыбка", "ok fine smile норм легкая"),
    e("🙃", Group::Smileys, "Upside down", "Вверх ногами", "sarcasm silly перевернутый сарказм"),
    e("😉", Group::Smileys, "Winking", "Подмигивание", "wink flirt подмигнуть намек"),
    e("😌", Group::Smileys, "Relieved", "Спокойствие", "calm peace relief покой умиротворение"),
    e("😍", Group::Smileys, "Heart eyes", "Влюблённый", "love crush heart любовь глаза сердца"),
    e("🥰", Group::Smileys, "Smiling with hearts", "Обожание", "love adore hearts нежность любовь сердца"),
    e("😘", Group::Smileys, "Blowing kiss", "Воздушный поцелуй", "kiss love heart поцелуй чмок любовь"),
    e("😋", Group::Smileys, "Yummy", "Вкусно", "delicious tongue food вкусно язык ням"),
    e("😛", Group::Smileys, "Tongue out", "Язык", "tongue playful tease язык дразнить шутка"),
    e("😜", Group::Smileys, "Winking tongue", "Шутник", "crazy wink tongue дурачиться прикол"),
    e("🤪", Group::Smileys, "Zany face", "Сумасшедший", "goofy wild crazy безумие угар"),
    e("🤨", Group::Smileys, "Raised eyebrow", "Подозрение", "skeptic doubt hmm сомнение бровь подозрительно"),
    e("🧐", Group::Smileys, "Monocle", "С моноклем", "inspect smart detective монокль изучать умный"),
    e("🤓", Group::Smileys, "Nerd", "Ботаник", "glasses geek smart очки умник гик"),
    e("😎", Group::Smileys, "Cool", "Крутой", "sunglasses cool awesome очки круто стиль"),
    e("🤩", Group::Smileys, "Star struck", "Восторг", "wow star amazing звезды вау восхищение"),
    e("🥳", Group::Smileys, "Partying", "Праздник", "party birthday celebrate вечеринка др ура"),
    e("😏", Group::Smileys, "Smirking", "Ухмылка", "smug sly smirk хитро ухмылка"),
    e("😒", Group::Smileys, "Unamused", "Недовольство", "meh bored annoyed скучно недовольный"),
    e("😞", Group::Smileys, "Disappointed", "Разочарование", "sad down грусть обида расстроен"),
    e("😔", Group::Smileys, "Pensive", "Задумчивый", "sad thoughtful печаль грустно вздох"),
    e("😕", Group::Smileys, "Confused", "Растерянный", "unsure confused непонятно смущен"),
    e("🙁", Group::Smileys, "Sad", "Грустный", "frown sad грусть печальный"),
    e("🥺", Group::Smileys, "Pleading", "Просящие глаза", "please puppy eyes умоляю пожалуйста мило"),
    e("🥹", Group::Smileys, "Holding back tears", "Трогательно", "touched proud tears умиление слезы радость"),
    e("😢", Group::Smileys, "Crying", "Плач", "tear sad cry слеза плачу грустно"),
    e("😭", Group::Smileys, "Loudly crying", "Рыдание", "sob cry tears рыдаю плачу горе"),
    e("😤", Group::Smileys, "Huffing", "Фырканье", "angry proud steam пар злость фырк"),
    e("😠", Group::Smileys, "Angry", "Злой", "mad angry злюсь сердитый"),
    e("😡", Group::Smileys, "Enraged", "Ярость", "furious red mad бесит гнев красный"),
    e("🤬", Group::Smileys, "Swearing", "Ругань", "curse angry swear мат ругается цензура"),
    e("🤯", Group::Smileys, "Exploding head", "Взрыв мозга", "mind blown shock шок взрыв мозг"),
    e("😳", Group::Smileys, "Flushed", "Смущение", "shy blush shock покраснел стыдно ой"),
    e("🥵", Group::Smileys, "Hot face", "Жарко", "heat sweat hot жара пекло"),
    e("🥶", Group::Smileys, "Cold face", "Холодно", "freezing ice cold мороз замерз холод"),
    e("😱", Group::Smileys, "Screaming", "Ужас", "fear shock scream страх кошмар шок"),
    e("😨", Group::Smileys, "Fearful", "Испуг", "scared afraid испугался страшно"),
    e("😰", Group::Smileys, "Anxious", "Тревога", "nervous sweat worry волнение страх"),
    e("🤗", Group::Smileys, "Hugging", "Объятия", "hug warm обнимашки обнять тепло"),
    e("🤔", Group::Smileys, "Thinking", "Размышление", "hmm think wonder думаю хм мысль"),
    e("🤭", Group::Smileys, "Hand over mouth", "Ой", "oops giggle хихи ой секрет"),
    e("🤫", Group::Smileys, "Shushing", "Тише", "quiet secret shh тсс тихо секрет"),
    e("😐", Group::Smileys, "Neutral", "Без эмоций", "poker face neutral покерфейс никак"),
    e("😑", Group::Smileys, "Expressionless", "Равнодушие", "blank tired устал ничего"),
    e("😬", Group::Smileys, "Grimacing", "Гримаса", "awkward cringe кринж неловко оскал"),
    e("🙄", Group::Smileys, "Eye roll", "Закатывает глаза", "whatever annoyed глаза мда скука"),
    e("😮", Group::Smileys, "Surprised", "Удивление", "wow surprised ого удивлен"),
    e("😴", Group::Smileys, "Sleeping", "Сон", "sleep zzz tired спать сон устал"),
    e("🥱", Group::Smileys, "Yawning", "Зевота", "bored sleepy зеваю скучно спать"),
    e("🤤", Group::Smileys, "Drooling", "Слюнки", "hungry want хочу вкусно"),
    e("🤢", Group::Smileys, "Nauseated", "Тошнота", "sick gross фу тошнит плохо"),
    e("🤧", Group::Smileys, "Sneezing", "Чихание", "cold sick allergy апчхи простуда"),
    e("🤒", Group::Smileys, "Sick", "Температура", "fever ill thermometer болею градусник"),
    e("🤑", Group::Smileys, "Money face", "Деньги", "rich cash dollar бабки богатство"),
    e("🤠", Group::Smileys, "Cowboy", "Ковбой", "hat western шляпа ковбой"),
    e("😈", Group::Smileys, "Smiling devil", "Чёртик", "evil mischievous devil бес хитрый зло"),
    e("👻", Group::Smileys, "Ghost", "Привидение", "boo halloween призрак бу"),
    e("💀", Group::Smileys, "Skull", "Череп", "dead skeleton rip смерть скелет"),
    e("👽", Group::Smileys, "Alien", "Пришелец", "ufo space инопланетянин нло"),
    e("🤖", Group::Smileys, "Robot", "Робот", "bot ai machine бот ии машина"),
    e("💩", Group::Smileys, "Poop", "Какашка", "shit funny poop прикол"),
    e("🤡", Group::Smileys, "Clown", "Клоун", "circus joke цирк шутка"),

    // Gestures
    e("👍", Group::Gestures, "Thumbs up", "Класс", "ok yes good like лайк да хорошо супер палец вверх"),
    e("👎", Group::Gestures, "Thumbs down", "Дизлайк", "no bad dislike плохо нет палец вниз"),
    e("👏", Group::Gestures, "Clapping", "Аплодисменты", "bravo applause clap браво хлопать молодец"),
    e("🙌", Group::Gestures, "Raising hands", "Ура", "hooray celebrate hands ура руки вверх успех"),
    e("🤝", Group::Gestures, "Handshake", "Рукопожатие", "deal agree partner сделка договорились дружба"),
    e("🙏", Group::Gestures, "Folded hands", "Спасибо / Пожалуйста", "please thanks pray спасибо прошу мольба"),
    e("✌️", Group::Gestures, "Victory", "Победа", "peace two v мир победа два"),
    e("🤞", Group::Gestures, "Crossed fingers", "На удачу", "luck hope удача пальцы крестиком"),
    e("🤘", Group::Gestures, "Rock on", "Рок", "metal rock коза металл круто"),
    e("👌", Group::Gestures, "OK hand", "Окей", "ok perfect nice ок отлично идеально"),
    e("🤏", Group::Gestures, "Pinching", "Чуть-чуть", "tiny small little немного чуть мало"),
    e("👈", Group::Gestures, "Pointing left", "Указатель влево", "left finger палец налево"),
    e("👉", Group::Gestures, "Pointing right", "Указатель вправо", "right finger палец направо"),
    e("👆", Group::Gestures, "Pointing up", "Указатель вверх", "up finger палец наверх"),
    e("👇", Group::Gestures, "Pointing down", "Указатель вниз", "down finger палец вниз"),
    e("☝️", Group::Gestures, "Index up", "Внимание", "idea one wait идея важно один"),
    e("👋", Group::Gestures, "Waving hand", "Привет / Пока", "hello hi bye wave привет пока машу"),
    e("🤙", Group::Gestures, "Call me", "Созвонимся", "shaka phone позвони шака"),
    e("💪", Group::Gestures, "Flexed biceps", "Сила", "strong gym power мощь спорт бицепс"),
    e("✍️", Group::Gestures, "Writing hand", "Пишу", "write note edit писать заметка"),
    e("🫡", Group::Gestures, "Saluting", "Есть / Честь", "salute respect yes sir так точно уважение"),
    e("🫶", Group::Gestures, "Heart hands", "Сердечко руками", "love hands heart любовь руки"),
    e("👀", Group::Gestures, "Eyes", "Глаза", "look see watch смотрю взгляд интересно"),
    e("🧠", Group::Gestures, "Brain", "Мозг", "smart think idea ум идея думать"),

    // Hearts & celebrations
    e("❤️", Group::Hearts, "Red heart", "Красное сердце", "love heart like любовь сердечко"),
    e("🧡", Group::Hearts, "Orange heart", "Оранжевое сердце", "heart orange любовь оранжевый"),
    e("💛", Group::Hearts, "Yellow heart", "Жёлтое сердце", "heart yellow любовь желтый"),
    e("💚", Group::Hearts, "Green heart", "Зелёное сердце", "heart green любовь зеленый"),
    e("💙", Group::Hearts, "Blue heart", "Синее сердце", "heart blue любовь синий"),
    e("💜", Group::Hearts, "Purple heart", "Фиолетовое сердце", "heart purple любовь фиолетовый"),
    e("🖤", Group::Hearts, "Black heart", "Чёрное сердце", "heart black любовь черный"),
    e("🤍", Group::Hearts, "White heart", "Белое сердце", "heart white любовь белый"),
    e("💔", Group::Hearts, "Broken heart", "Разбитое сердце", "sad breakup heart боль расставание"),
    e("❤️‍🔥", Group::Hearts, "Heart on fire", "Пылающее сердце", "passion fire love страсть огонь"),
    e("💕", Group::Hearts, "Two hearts", "Два сердца", "love hearts любовь"),
    e("💖", Group::Hearts, "Sparkling heart", "Сияющее сердце", "love sparkle блеск любовь"),
    e("🔥", Group::Hearts, "Fire", "Огонь", "hot lit flame fire топ круто пламя жара"),
    e("✨", Group::Hearts, "Sparkles", "Искры", "magic shine stars блеск магия красота"),
    e("⭐", Group::Hearts, "Star", "Звезда", "favorite rating star избранное рейтинг"),
    e("🌟", Group::Hearts, "Glowing star", "Сияющая звезда", "shine star блеск успех"),
    e("💫", Group::Hearts, "Dizzy star", "Комета", "sparkle star звезда космос"),
    e("⚡", Group::Hearts, "Lightning", "Молния", "fast energy bolt electric быстро энергия ток"),
    e("💥", Group::Hearts, "Collision", "Взрыв", "boom bang crash бум бах"),
    e("🎉", Group::Hearts, "Party popper", "Хлопушка", "celebrate congrats party поздравляю ура праздник"),
    e("🎊", Group::Hearts, "Confetti", "Конфетти", "celebrate party праздник"),
    e("🎈", Group::Hearts, "Balloon", "Шарик", "birthday party день рождения шар"),
    e("🎁", Group::Hearts, "Gift", "Подарок", "present birthday сюрприз презент"),
    e("🏆", Group::Hearts, "Trophy", "Кубок", "winner award cup победа приз чемпион"),
    e("🥇", Group::Hearts, "Gold medal", "Золотая медаль", "first winner gold первое место золото"),
    e("🎯", Group::Hearts, "Bullseye", "В цель", "target goal точно цель мишень"),
    e("💯", Group::Hearts, "Hundred points", "Сто процентов", "100 perfect true сотка точно факт"),
    e("🎵", Group::Hearts, "Musical note", "Нота", "music song sound музыка песня звук"),
    e("🎶", Group::Hearts, "Music notes", "Мелодия", "music song melody музыка ноты"),

    // Nature & food
    e("☀️", Group::Nature, "Sun", "Солнце", "sunny weather bright день тепло ясно"),
    e("⛅", Group::Nature, "Partly cloudy", "Переменная облачность", "weather cloud sun погода облако"),
    e("☁️", Group::Nature, "Cloud", "Облако", "weather cloud туча пасмурно"),
    e("🌧️", Group::Nature, "Rain", "Дождь", "weather rain ливень погода"),
    e("⛈️", Group::Nature, "Storm", "Гроза", "thunder lightning storm гром молния"),
    e("❄️", Group::Nature, "Snowflake", "Снежинка", "snow winter cold зима снег холод"),
    e("🌈", Group::Nature, "Rainbow", "Радуга", "colors sky цвета небо"),
    e("🌙", Group::Nature, "Crescent moon", "Луна", "night moon месяц ночь"),
    e("🌍", Group::Nature, "Earth", "Земля", "world globe planet мир планета"),
    e("🌊", Group::Nature, "Wave", "Волна", "sea ocean water море океан вода"),
    e("🌸", Group::Nature, "Cherry blossom", "Сакура", "flower pink spring цветок весна"),
    e("🌹", Group::Nature, "Rose", "Роза", "flower love red цветок"),
    e("🍀", Group::Nature, "Four leaf clover", "Клевер", "luck green удача трава"),
    e("🐶", Group::Nature, "Dog", "Собака", "puppy pet пес щенок"),
    e("🐱", Group::Nature, "Cat", "Кот", "kitty pet котик кошка мяу"),
    e("🦊", Group::Nature, "Fox", "Лиса", "animal fox лисица"),
    e("🐻", Group::Nature, "Bear", "Медведь", "animal bear мишка"),
    e("🐼", Group::Nature, "Panda", "Панда", "animal panda медведь"),
    e("🦁", Group::Nature, "Lion", "Лев", "animal king лев царь"),
    e("🐸", Group::Nature, "Frog", "Лягушка", "pepo frog жаба"),
    e("🦋", Group::Nature, "Butterfly", "Бабочка", "insect nature насекомое"),
    e("🍕", Group::Nature, "Pizza", "Пицца", "food pizza еда обед"),
    e("🍔", Group::Nature, "Burger", "Бургер", "food fastfood еда обед"),
    e("🍣", Group::Nature, "Sushi", "Суши", "food japan роллы еда"),
    e("🎂", Group::Nature, "Birthday cake", "Торт", "cake birthday sweet др десерт"),
    e("☕", Group::Nature, "Coffee", "Кофе", "tea morning drink утро чай напиток"),
    e("🍵", Group::Nature, "Tea", "Чай", "green tea drink напиток"),
    e("🍺", Group::Nature, "Beer", "Пиво", "drink pub cheers напиток"),
    e("🍎", Group::Nature, "Apple", "Яблоко", "fruit red фрукт"),
    e("🍓", Group::Nature, "Strawberry", "Клубника", "berry fruit ягода"),

    // Objects & tech
    e("💻", Group::Objects, "Laptop", "Ноутбук", "computer code work pc комп работа код"),
    e("🖥️", Group::Objects, "Desktop", "Компьютер", "monitor pc screen экран монитор пк"),
    e("⌨️", Group::Objects, "Keyboard", "Клавиатура", "type keys печать клавиши"),
    e("📱", Group::Objects, "Phone", "Телефон", "mobile smartphone мобильный смартфон"),
    e("🎧", Group::Objects, "Headphones", "Наушники", "music audio sound музыка звук"),
    e("🎮", Group::Objects, "Game controller", "Геймпад", "game play gaming игра джойстик"),
    e("📷", Group::Objects, "Camera", "Камера", "photo picture фото снимок"),
    e("🎥", Group::Objects, "Video camera", "Видеокамера", "movie film video видео кино"),
    e("💡", Group::Objects, "Light bulb", "Идея / Лампочка", "idea tip bright мысль совет свет"),
    e("🔋", Group::Objects, "Battery", "Батарея", "power charge заряд питание"),
    e("🔌", Group::Objects, "Plug", "Вилка / Питание", "electric cable розетка провод"),
    e("📚", Group::Objects, "Books", "Книги", "read study learn учеба чтение"),
    e("📝", Group::Objects, "Memo", "Заметка", "note write text запись список"),
    e("📌", Group::Objects, "Pushpin", "Кнопка / Закрепить", "pin note закрепить важно"),
    e("📎", Group::Objects, "Paperclip", "Скрепка", "attach file вложение файл"),
    e("🔒", Group::Objects, "Locked", "Замок", "security private safe пароль защита секрет"),
    e("🔓", Group::Objects, "Unlocked", "Открытый замок", "open unlock доступ открыто"),
    e("🔑", Group::Objects, "Key", "Ключ", "password access пароль доступ код"),
    e("🛡️", Group::Objects, "Shield", "Щит", "protect security защита безопасность"),
    e("⚙️", Group::Objects, "Gear", "Настройки", "settings config шестеренка параметры"),
    e("🔧", Group::Objects, "Wrench", "Гаечный ключ", "fix tool repair ремонт инструмент"),
    e("📦", Group::Objects, "Package", "Посылка", "box delivery коробка доставка релиз"),
    e("📧", Group::Objects, "Email", "Почта", "mail letter письмо сообщение"),
    e("📅", Group::Objects, "Calendar", "Календарь", "date schedule дата расписание"),
    e("⏰", Group::Objects, "Alarm clock", "Будильник", "time wake alarm время подъем"),
    e("⏱️", Group::Objects, "Stopwatch", "Секундомер", "timer speed время таймер"),
    e("🚀", Group::Objects, "Rocket", "Ракета", "launch fast space запуск старт космос"),
    e("✈️", Group::Objects, "Airplane", "Самолёт", "travel flight полет путешествие"),
    e("🚗", Group::Objects, "Car", "Машина", "drive auto авто автомобиль"),
    e("🏠", Group::Objects, "House", "Дом", "home building жилье домой"),
    e("💰", Group::Objects, "Money bag", "Мешок денег", "cash rich salary деньги зарплата"),
    e("💳", Group::Objects, "Credit card", "Банковская карта", "pay card оплата карта"),
    e("💎", Group::Objects, "Gem", "Кристалл", "diamond jewel алмаз бриллиант"),

    // Symbols (arrows, checks, punctuation, math, currency, keys, misc)
    e("→", Group::Symbols, "Right arrow", "Стрелка вправо", "arrow right next стрелка направо далее"),
    e("←", Group::Symbols, "Left arrow", "Стрелка влево", "arrow left back стрелка налево назад"),
    e("↑", Group::Symbols, "Up arrow", "Стрелка вверх", "arrow up стрелка наверх"),
    e("↓", Group::Symbols, "Down arrow", "Стрелка вниз", "arrow down стрелка вниз"),
    e("↔", Group::Symbols, "Left right arrow", "Двусторонняя стрелка", "arrow both стрелка влево вправо"),
    e("↕", Group::Symbols, "Up down arrow", "Вертикальная стрелка", "arrow vertical стрелка вверх вниз"),
    e("↗", Group::Symbols, "Up right arrow", "Стрелка вверх-вправо", "arrow link external внешняя ссылка"),
    e("↘", Group::Symbols, "Down right arrow", "Стрелка вниз-вправо", "arrow diagonal"),
    e("↩", Group::Symbols, "Return arrow", "Стрелка возврата", "undo back enter возврат отмена"),
    e("⇒", Group::Symbols, "Double right arrow", "Следовательно", "implies arrow logic двойная стрелка значит"),
    e("⇔", Group::Symbols, "Double arrow", "Равносильно", "iff arrow logic эквивалентно"),
    e("➜", Group::Symbols, "Heavy arrow", "Жирная стрелка", "arrow right pointer стрелка вправо"),
    e("✓", Group::Symbols, "Check mark", "Галочка", "check ok done yes tick ок готово да"),
    e("✔", Group::Symbols, "Heavy check mark", "Жирная галочка", "check ok done yes ок выполнено"),
    e("✅", Group::Symbols, "Green check", "Зелёная галочка", "check done ok yes готово успешно"),
    e("✕", Group::Symbols, "Cross mark", "Крестик", "x close cancel no нет отмена закрыть"),
    e("✖", Group::Symbols, "Heavy cross", "Жирный крестик", "x close cancel no крест нет"),
    e("❌", Group::Symbols, "Red cross", "Красный крестик", "error no wrong fail ошибка нет нельзя"),
    e("⚠️", Group::Symbols, "Warning", "Внимание", "alert caution danger предупреждение осторожно"),
    e("❓", Group::Symbols, "Question mark", "Вопрос", "question help ask вопрос помощь"),
    e("❗", Group::Symbols, "Exclamation mark", "Восклицание", "important alert важно внимание"),
    e("🚫", Group::Symbols, "Prohibited", "Запрещено", "ban stop no нельзя стоп"),
    e("—", Group::Symbols, "Em dash", "Длинное тире", "dash punctuation typographic тире дефис"),
    e("–", Group::Symbols, "En dash", "Короткое тире", "dash range punctuation тире диапазон"),
    e("…", Group::Symbols, "Ellipsis", "Многоточие", "dots punctuation три точки"),
    e("«", Group::Symbols, "Left guillemet", "Левая кавычка-ёлочка", "quote russian кавычки елочки"),
    e("»", Group::Symbols, "Right guillemet", "Правая кавычка-ёлочка", "quote russian кавычки елочки"),
    e("“", Group::Symbols, "Left quote", "Левая кавычка", "quote english кавычки"),
    e("”", Group::Symbols, "Right quote", "Правая кавычка", "quote english кавычки"),
    e("•", Group::Symbols, "Bullet", "Маркер списка", "dot list bullet точка список"),
    e("·", Group::Symbols, "Middle dot", "Средняя точка", "interpunct separator dot точка разделитель"),
    e("№", Group::Symbols, "Numero sign", "Знак номера", "number no номер число"),
    e("§", Group::Symbols, "Section sign", "Параграф", "section law paragraph пункт закон"),
    e("©", Group::Symbols, "Copyright", "Знак копирайта", "copyright author права автор"),
    e("®", Group::Symbols, "Registered", "Зарегистрировано", "trademark brand марка бренд"),
    e("™", Group::Symbols, "Trademark", "Торговая марка", "tm brand бренд"),
    e("°", Group::Symbols, "Degree", "Градус", "temperature angle celsius температура угол"),
    e("±", Group::Symbols, "Plus minus", "Плюс-минус", "math approx плюс минус примерно"),
    e("×", Group::Symbols, "Multiply", "Умножение", "math times cross умножить крест"),
    e("÷", Group::Symbols, "Divide", "Деление", "math division разделить"),
    e("≠", Group::Symbols, "Not equal", "Не равно", "math unequal не равно"),
    e("≈", Group::Symbols, "Approximately", "Приблизительно", "math approx примерно около"),
    e("≤", Group::Symbols, "Less or equal", "Меньше или равно", "math compare меньше равно"),
    e("≥", Group::Symbols, "Greater or equal", "Больше или равно", "math compare больше равно"),
    e("∞", Group::Symbols, "Infinity", "Бесконечность", "math forever бесконечно вечность"),
    e("√", Group::Symbols, "Square root", "Квадратный корень", "math sqrt root корень"),
    e("∑", Group::Symbols, "Summation", "Сумма", "math sum sigma сумма сигма"),
    e("π", Group::Symbols, "Pi", "Число пи", "math pi circle пи математика"),
    e("‰", Group::Symbols, "Per mille", "Промилле", "percent math промилле процент"),
    e("₽", Group::Symbols, "Ruble sign", "Знак рубля", "currency money rub ruble рубль деньги валюта"),
    e("$", Group::Symbols, "Dollar sign", "Доллар", "currency money usd dollar бакс деньги валюта"),
    e("€", Group::Symbols, "Euro sign", "Евро", "currency money eur euro евро деньги валюта"),
    e("£", Group::Symbols, "Pound sign", "Фунт", "currency money gbp pound фунт деньги валюта"),
    e("¥", Group::Symbols, "Yen sign", "Иена / Юань", "currency money jpy cny иена юань валюта"),
    e("₴", Group::Symbols, "Hryvnia sign", "Гривна", "currency money uah гривна валюта"),
    e("₸", Group::Symbols, "Tenge sign", "Тенге", "currency money kzt тенге валюта"),
    e("₿", Group::Symbols, "Bitcoin sign", "Биткоин", "crypto btc bitcoin крипта валюта"),
    e("★", Group::Symbols, "Black star", "Закрашенная звезда", "star rating symbol звезда"),
    e("☆", Group::Symbols, "White star", "Контурная звезда", "star outline symbol звезда"),
    e("✦", Group::Symbols, "Four pointed star", "Четырёхконечная звезда", "sparkle star symbol искра"),
    e("♠", Group::Symbols, "Spade", "Пики", "cards suit пики карты"),
    e("♣", Group::Symbols, "Club", "Трефы", "cards suit трефы крести карты"),
    e("♥", Group::Symbols, "Heart suit", "Червы", "cards suit love черви сердце карты"),
    e("♦", Group::Symbols, "Diamond suit", "Бубны", "cards suit бубны карты"),
    e("⌘", Group::Symbols, "Command key", "Клавиша Command", "mac key cmd клавиша"),
    e("⌥", Group::Symbols, "Option key", "Клавиша Option", "mac key alt клавиша"),
    e("⇧", Group::Symbols, "Shift key", "Клавиша Shift", "key shift клавиша"),
    e("⏎", Group::Symbols, "Return symbol", "Клавиша Enter", "key enter return ввод клавиша"),
];

fn fold_str(s: &str) -> String {
    s.chars().map(fold).collect()
}

fn word_prefix(haystack: &str, needle: &str) -> bool {
    haystack.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(needle))
}

/// Filter the catalog by a query in Russian or English, ranking exact/prefix and recent hits first.
pub fn search(query: &str, recent: &Recent) -> Vec<usize> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return (0..CATALOG.len()).collect();
    }
    let words: Vec<String> = trimmed.split_whitespace().map(fold_str).filter(|w| !w.is_empty()).collect();
    let recent_idx = recent.indices();
    let mut hits: Vec<(u8, usize, usize)> = Vec::new();
    for (i, entry) in CATALOG.iter().enumerate() {
        if entry.glyph == trimmed {
            hits.push((0, 0, i));
            continue;
        }
        if words.is_empty() {
            continue;
        }
        let ru = fold_str(entry.ru);
        let en = fold_str(entry.en);
        let tags = fold_str(entry.tags);
        let mut best_rank = 0u8;
        let mut matched = true;
        for w in &words {
            let r = if word_prefix(&ru, w) || word_prefix(&en, w) {
                1
            } else if ru.contains(w.as_str()) || en.contains(w.as_str()) {
                2
            } else if word_prefix(&tags, w) {
                3
            } else if tags.contains(w.as_str()) {
                4
            } else {
                matched = false;
                break;
            };
            best_rank = best_rank.max(r);
        }
        if matched {
            let rec_pos = recent_idx.iter().position(|&r| r == i).unwrap_or(usize::MAX);
            hits.push((best_rank, rec_pos, i));
        }
    }
    hits.sort_by_key(|&(rank, rec, idx)| (rank, rec, idx));
    hits.into_iter().map(|(_, _, idx)| idx).collect()
}

/// Sections for the Win+V emoji/symbols tab: Recent at top + groups when browsing, or one filtered section when searching.
pub fn sections(query: &str, recent: &Recent) -> Vec<Section> {
    if !query.trim().is_empty() {
        let items = search(query, recent);
        return if items.is_empty() { vec![] } else { vec![Section { title: "", items }] };
    }
    let mut out = Vec::new();
    let rec = recent.indices();
    if !rec.is_empty() {
        out.push(Section { title: tr("Recent"), items: rec });
    }
    for g in Group::ALL {
        let items: Vec<usize> = CATALOG.iter().enumerate().filter(|(_, e)| e.group == g).map(|(i, _)| i).collect();
        if !items.is_empty() {
            out.push(Section { title: g.label(), items });
        }
    }
    out
}

pub fn total(sections: &[Section]) -> usize {
    sections.iter().map(|s| s.items.len()).sum()
}

pub fn at(sections: &[Section], mut flat: usize) -> Option<usize> {
    for s in sections {
        if flat < s.items.len() {
            return Some(s.items[flat]);
        }
        flat -= s.items.len();
    }
    None
}

/// Visual rows of `(flat_start, len)` across all sections for keyboard navigation.
fn rows(sections: &[Section], cols: usize) -> Vec<(usize, usize)> {
    let cols = cols.max(1);
    let mut out = Vec::new();
    let mut flat = 0;
    for s in sections {
        let mut left = s.items.len();
        while left > 0 {
            let take = left.min(cols);
            out.push((flat, take));
            flat += take;
            left -= take;
        }
    }
    out
}

/// Move a flat selection index by `(dr, dc)` rows/columns across variable-width section rows.
pub fn move_in_grid(sections: &[Section], cols: usize, from: usize, dr: isize, dc: isize) -> usize {
    let n = total(sections);
    if n == 0 {
        return 0;
    }
    let from = from.min(n - 1);
    if dr == 0 {
        return (from as isize + dc).clamp(0, (n - 1) as isize) as usize;
    }
    let visual = rows(sections, cols);
    let Some((ri, &(start, _))) = visual.iter().enumerate().find(|(_, &(s, len))| from >= s && from < s + len) else {
        return from;
    };
    let col = from - start;
    let target = (ri as isize + dr).clamp(0, (visual.len() - 1) as isize) as usize;
    let (t_start, t_len) = visual[target];
    t_start + col.min(t_len - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_has_unique_glyphs_and_bilingual_names() {
        let mut seen = HashSet::new();
        for entry in CATALOG {
            assert!(seen.insert(entry.glyph), "duplicate glyph: {}", entry.glyph);
            assert!(!entry.en.is_empty() && !entry.ru.is_empty(), "missing name for {}", entry.glyph);
        }
        assert!(CATALOG.iter().any(|e| e.group == Group::Symbols));
        assert!(CATALOG.iter().any(|e| e.group == Group::Smileys));
    }

    #[test]
    fn searches_russian_and_english_including_symbols_and_yo_folding() {
        let recent = Recent::default();
        let ru_fire = search("огонь", &recent);
        assert_eq!(CATALOG[ru_fire[0]].glyph, "🔥");
        let en_fire = search("fire", &recent);
        assert!(en_fire.iter().any(|&i| CATALOG[i].glyph == "🔥"));
        // ё folds to е so "слез" matches "Смех до слёз"
        let tears = search("слез", &recent);
        assert!(tears.iter().any(|&i| CATALOG[i].glyph == "😂"));
        // Symbols in RU and EN
        let ruble_ru = search("рубль", &recent);
        assert_eq!(CATALOG[ruble_ru[0]].glyph, "₽");
        let ruble_en = search("ruble", &recent);
        assert_eq!(CATALOG[ruble_en[0]].glyph, "₽");
        let arrow = search("стрелка вправо", &recent);
        assert_eq!(CATALOG[arrow[0]].glyph, "→");
        let dash = search("тире", &recent);
        assert!(dash.iter().any(|&i| CATALOG[i].glyph == "—"));
        assert!(search("несуществующийзапросxyz", &recent).is_empty());
    }

    #[test]
    fn recent_items_stay_at_top_deduplicated_and_persisted() {
        let mut rec = Recent::default();
        assert!(rec.record("🔥"));
        assert!(rec.record("→"));
        assert!(rec.record("🔥"));
        assert!(!rec.record("not-in-catalog"));
        assert_eq!(rec.glyphs, vec!["🔥", "→"]);

        let wire = serde_json::to_string(&rec).unwrap();
        let back: Recent = serde_json::from_str(&wire).unwrap();
        assert_eq!(back, rec);

        let secs = sections("", &back);
        assert_eq!(secs[0].items.len(), 2);
        assert_eq!(CATALOG[secs[0].items[0]].glyph, "🔥");
        assert_eq!(CATALOG[secs[0].items[1]].glyph, "→");

        // Grid navigation across short recent row (2 items) into first group row (12 items).
        assert_eq!(move_in_grid(&secs, 12, 1, 1, 0), 3); // col 1 of row 0 -> col 1 of row 1 (start 2 + 1)
        assert_eq!(move_in_grid(&secs, 12, 10, -1, 0), 1); // col 8 of row 1 -> clamped to col 1 of row 0
        assert_eq!(move_in_grid(&secs, 12, 1, 0, 1), 2);
    }
}
