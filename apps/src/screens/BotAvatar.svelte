<script lang="ts">
  import { avatarColors, avatarShapes, validAvatar, type BotAvatar } from '../lib/bot-avatar'
  let {avatar,size=24}: {avatar?:BotAvatar;size?:number} = $props()
  const selected=$derived(validAvatar(avatar))
  const shape=$derived(avatarShapes[selected.shape])
  const detail=$derived('detail' in shape ? shape.detail : undefined)
</script>

<svg aria-hidden="true" data-avatar-shape={selected.shape} data-avatar-color={selected.color} width={size} height={size}
  viewBox="0 0 36 36" stroke="#152238" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
  <path d={shape.path} fill={avatarColors[selected.color].hex}/>
  {#if detail}<path d={detail} fill="none"/>{/if}
  <path d={selected.shape==='moon' ? 'M11 17l-1 3m5-3-1 3' : 'M14 17l-1 3m7-3-1 3'} fill="none"/>
</svg>
<style>svg { display:block; flex:none; }</style>
