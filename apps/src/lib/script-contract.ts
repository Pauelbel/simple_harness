// Static draft profile of the first-line RFC. No schema or package resolution.
const prefix = '# script-contract: '
const fields = ['version','script_version','input_schema','output_schema','dependencies','permissions']
const number = '(?:0|[1-9][0-9]*)'
const identifier = '(?:' + number + '|[0-9]*[A-Za-z-][0-9A-Za-z-]*)'
const semver = new RegExp('^'+number+'\\.'+number+'\\.'+number+'(?:-'+identifier+'(?:\\.'+identifier+')*)?(?:\\+[0-9A-Za-z-]+(?:\\.[0-9A-Za-z-]+)*)?$')
const types = ['object','array','string','integer','number','boolean','null']

function record(value:unknown):value is Record<string,unknown> {
  return typeof value==='object' && value!==null && !Array.isArray(value)
}

export function checkScriptContract(source:string):string {
  if(source.length>16384 || new TextEncoder().encode(source).length>16384) return 'Черновик превышает 16 КиБ.'
  const header=source.split(/\r?\n/,1)[0]
  if(!header.startsWith(prefix)) return 'Первая строка должна начинаться с # script-contract: и содержать JSON.'
  let data:unknown
  try {data=JSON.parse(header.slice(prefix.length))} catch {return 'Некорректный JSON в первой строке.'}
  if(!record(data)) return 'Декларация должна быть объектом JSON.'
  for(const field of fields) if(!Object.hasOwn(data,field)) return 'Отсутствует поле '+field+'.'
  if(Object.keys(data).some(key=>!fields.includes(key))) return 'В декларации есть неподдерживаемое поле.'
  if(data.version!==1) return 'Поддерживается версия контракта 1.'
  if(typeof data.script_version!=='string' || !semver.test(data.script_version)) return 'script_version должна соответствовать SemVer.'
  for(const field of ['input_schema','output_schema']){
    const schema=data[field]
    if(!record(schema) || Object.keys(schema).length!==1 || typeof schema.type!=='string' || !types.includes(schema.type)) {
      return field+': поддерживается схема с единственным полем type и стандартным типом JSON Schema.'
    }
  }
  if(!record(data.dependencies)) return 'dependencies должен быть объектом с точными версиями пакетов.'
  const names=new Set<string>()
  for(const [name,version] of Object.entries(data.dependencies)){
    const normalized=name.toLowerCase().replace(/[-_.]+/g,'-')
    if(!/^[a-z0-9](?:[a-z0-9._-]*[a-z0-9])?$/i.test(name) || names.has(normalized) ||
       typeof version!=='string' || !/^[0-9]+(?:\.[0-9]+)*$/.test(version)) return 'dependencies: нужны уникальные имена и точные числовые версии.'
    names.add(normalized)
  }
  if(!Array.isArray(data.permissions) || data.permissions.length) return 'Для локального черновика поддерживается только permissions: [].'
  return 'Декларация соответствует профилю черновика. Запуск требует отдельной проверки.'
}
