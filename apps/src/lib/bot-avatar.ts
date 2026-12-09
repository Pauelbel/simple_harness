export const avatarShapes = {
  cloud: { label:'Тучка', path:'M8 26C1 26 1 17 8 16c0-5 4-9 9-9 4 0 7 2 8 5 5 0 7 3 7 7 0 4-3 7-7 7Z'},
  drop: { label:'Капля', path:'M18 3C14 9 7 15 7 22a11 11 0 0 0 22 0c0-7-7-13-11-19Z'},
  planet: { label:'Планета', path:'M18 5a13 13 0 1 0 0 26 13 13 0 0 0 0-26Z', detail:'M5 16c-3 2-4 4-3 6 2 4 32 0 32-7 0-2-3-3-6-3'},
  moon: { label:'Месяц', path:'M24 5C14 0 5 9 5 19a13 13 0 0 0 23 8C15 29 13 11 24 5Z'},
  star: { label:'Звезда', path:'M18 3l5 9 10 2-7 7 1 11-9-5-9 5 1-11-7-7 10-2Z'},
  comet: { label:'Комета', path:'M5 28c-7-9 3-20 27-23l-6 7 6 1-8 7 3 1c-5 9-16 14-22 7Z'},
  earth: { label:'Земля', path:'M18 4a14 14 0 1 0 0 28 14 14 0 0 0 0-28Z', detail:'M8 8l5 2-4 4 4 3-1 5-3 1-2-4-3-1'},
  sun: { label:'Солнце', path:'M18 8a10 10 0 1 0 0 20 10 10 0 0 0 0-20Z', detail:'M18 2v3m0 26v3M2 18h3m26 0h3M6 6l2 2m20 20 2 2M6 30l2-2M28 8l2-2'},
  asteroid: { label:'Астероид', path:'M7 8l9-4 8 2 7 7 1 8-6 8-8 3-7-2-7-6-1-8Z', detail:'M23 8l4 4m-2 11-2 2'},
  rocket: { label:'Ракета', path:'M18 3c6 4 9 10 9 17l5 8h-8l-1 4H13l-1-4H4l5-8c0-7 3-13 9-17Z', detail:'M12 12q6 3 12 0'},
} satisfies Record<string,{label:string;path:string;detail?:string}>

export const avatarColors = {
  sky:{label:'Голубой',hex:'#12B2EA'}, blue:{label:'Синий',hex:'#548AFF'},
  teal:{label:'Бирюзовый',hex:'#2DCDB3'}, green:{label:'Зелёный',hex:'#62C981'},
  lime:{label:'Лаймовый',hex:'#B6D74C'}, yellow:{label:'Жёлтый',hex:'#F6CE4E'},
  orange:{label:'Оранжевый',hex:'#FF9D45'}, coral:{label:'Коралловый',hex:'#F87872'},
  pink:{label:'Розовый',hex:'#EC80B6'}, purple:{label:'Фиолетовый',hex:'#AA8BF4'},
}
export type BotAvatar = {shape:keyof typeof avatarShapes; color:keyof typeof avatarColors}
export const defaultAvatar: BotAvatar = {shape:'cloud',color:'sky'}
export function validAvatar(avatar?: BotAvatar): BotAvatar {
  return avatar && Object.hasOwn(avatarShapes,avatar.shape) && Object.hasOwn(avatarColors,avatar.color)
    ? {shape:avatar.shape,color:avatar.color} : {...defaultAvatar}
}
