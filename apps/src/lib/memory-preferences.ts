import { cleanFact, uncertain } from '../../../plugins/memory/memory.ts'

type Preference = { key: 'address' | 'tone' | 'length' | 'language'; text: string }
const quotes: Record<string, string> = { '«': '»', '“': '”', '„': '“', '"': '"', "'": "'" }

function unquote(value: string) {
  return quotes[value[0]] === value.at(-1) ? value.slice(1, -1).trim() : value
}

// Keep the supplied grammatical case. A title can include a proper name, not a trailing task.
function nickname(raw: string) {
  const name = unquote(raw)
  if (name.length > 48 || !/^\p{L}+(?:[-'’]\p{L}+)*(?: \p{Lu}[\p{L}'’-]*){0,2}$/u.test(name)) return
  if (/(?:^| )(?:так|это|как|тоже|больше|иначе|не|никак|пока|иногда|только|просто|пожалуйста|например|если|сюда|туда|домой|потом|позже|всегда|когда|временно|разово|в|на|по|за|к|с|для|без|при|или|и)(?:[ -]|$)/iu.test(name)) return
  return name
}

function address(text: string): Preference | undefined {
  const match = text.match(/^((?:больше )?не |перестань )?(?:(?:называй(?:те)?|назови(?:те)?|назвать|называть|зови(?:те)?|звать) меня|обращай(?:ся|тесь) ко мне) (.+)$/iu)
  if (!match) return
  const negative = !!match[1]
  const value = match[2].replace(negative ? /^больше /iu : /^просто /iu, '')
  const change = negative
    ? value.match(/^(.+), (?:а )?(?:зови|называй) (?:меня )?(.+)$/iu)
    : value.match(/^не (.+?),? а (.+)$/iu)
  if (change && !nickname(change[1])) return
  const name = nickname(change?.[2] ?? value.replace(/^как к /iu, ''))
  if (!name) return
  const phrase = /^как к /iu.test(value) ? 'Обращайся ко мне как к ' : 'Называй меня '
  return { key: 'address', text: (negative && !change ? 'Не ' + phrase.toLowerCase() : phrase) + name }
}

export function preference(message: string): Preference | undefined {
  // Match a whole request. Only an explicit polite request may end with a question mark.
  let text = cleanFact(message).replace(/[.!]+$/u, '').replace(/, пожалуйста, /iu, ' ')
    .replace(/^(?:привет|слушай|кстати), /iu, '')
    .replace(/^(?:(?:нет,|пожалуйста|теперь|впредь|отныне|всегда|лучше|с этого момента|прошу(?: тебя| вас)?),? ){1,3}/iu, '')
  const polite = text.match(/^(?:(?:ты |вы )?мож(?:ешь|ете)|(?:не )?мог(?: бы ты|ли бы вы)),? (.+)$/iu)
  if (polite) text = polite[1].replace(/\?$/u, '').replace(/^пожалуйста,? /iu, '')
  if (!text || uncertain.test(text)) return
  text = text.replace(/,? пожалуйста$/iu, '')
    .replace(/^меня (?:можно )?(называть|звать|называй|зови) /iu, '$1 меня ')
    .replace(/^давай(?:,? ты)? (?:будешь )?(?:звать|называть) меня /iu, 'Называй меня ')
    .replace(/^(?:я )?хочу,? чтобы (?:ты|вы) (?:(?:называл|звал)[аи]? меня|меня (?:называл|звал)[аи]?) /iu, 'Называй меня ')

  const tone = text.match(/^(?:давай(?:те)?(?: перейд[её]м)?|обращай(?:ся|тесь) ко мне|общай(?:ся|тесь) со мной) на (.+)$/iu)
  if (tone) {
    const form = unquote(tone[1]).toLowerCase()
    if (form === 'ты' || form === 'вы') return { key: 'tone', text: 'Обращайся ко мне на «' + form + '»' }
    return
  }
  const style = text.match(/^(?:отвечай(?:те)?|пиши(?:те)?|отвечать|писать) (?:мне )?(?:всегда )?(.+)$/iu)?.[1].toLowerCase()
  if (style) {
    if (/^(?:кратко|коротко|лаконично)$/u.test(style)) return { key: 'length', text: 'Краткие ответы' }
    if (/^(?:подробно|детально|разв[её]рнуто)$/u.test(style)) return { key: 'length', text: 'Подробные ответы' }
    const lang = style.match(/^(?:по-([а-яё]+)и|на ([а-яё]+)ом(?: языке)?)$/u)
    const stem = lang?.[1] ?? lang?.[2]
    if (stem && /^(?:русск|английск|французск|испанск|немецк|итальянск|китайск|японск|украинск|польск|корейск|казахск)$/u.test(stem)) {
      return { key: 'language', text: 'Отвечай по-' + stem + 'и' }
    }
    return
  }
  const length = text.match(/^(?:я )?предпочитаю (краткие|короткие|подробные|разв[её]рнутые) ответы$/iu)
  if (length) return { key: 'length', text: /^к/iu.test(length[1]) ? 'Краткие ответы' : 'Подробные ответы' }
  return address(text)
}

export function preferenceKey(text: string): string | undefined {
  if (/^(?:Краткие|Подробные) ответы[.!]?$/iu.test(text.trim())) return 'length'
  return preference(text)?.key
}
