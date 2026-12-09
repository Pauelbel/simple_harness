<script lang="ts">
  import BotAvatarIcon from './BotAvatar.svelte'
  import { avatarColors, avatarShapes, type BotAvatar } from '../lib/bot-avatar'
  let {value=$bindable()}: {value:BotAvatar} = $props()
  const shapes=Object.keys(avatarShapes) as (keyof typeof avatarShapes)[]
  const colors=Object.keys(avatarColors) as (keyof typeof avatarColors)[]
</script>

<div class="avatar-picker">
  <div class="avatar-preview"><BotAvatarIcon avatar={value} size={30}/><span>Аватар</span></div>
  <div class="choices" role="group" aria-label="Форма аватара">
    {#each shapes as shape}
      <button type="button" aria-label={avatarShapes[shape].label} title={avatarShapes[shape].label}
        aria-pressed={value.shape===shape} onclick={()=>value={...value,shape}}>
        <BotAvatarIcon avatar={{shape,color:value.color}} size={22}/>
      </button>
    {/each}
  </div>
  <div class="choices" role="group" aria-label="Цвет аватара">
    {#each colors as color}
      <button type="button" aria-label={avatarColors[color].label} title={avatarColors[color].label}
        aria-pressed={value.color===color} onclick={()=>value={...value,color}}>
        <i style:background={avatarColors[color].hex}></i>
      </button>
    {/each}
  </div>
</div>

<style>
  .avatar-picker { display:grid; min-width:0; gap:6px; border:1px solid var(--border); border-radius:8px; padding:5px; }
  .avatar-preview { display:flex; gap:8px; align-items:center; font-weight:600; }
  .choices { display:grid; grid-template-columns:repeat(10,minmax(0,1fr)); gap:3px; }
  button { display:grid; place-items:center; min-width:0; min-height:26px; padding:1px; border:1px solid transparent;
    border-radius:5px; background:transparent; color:inherit; cursor:pointer; }
  button:hover { background:var(--hover); }
  button[aria-pressed=true] { border-color:var(--accent); background:var(--selected); }
  button:focus-visible { outline:1px solid var(--accent); outline-offset:1px; }
  i { width:15px; height:15px; border-radius:50%; border:1px solid #15223880; }
</style>
