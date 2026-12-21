<script lang="ts">
  import { onMount } from 'svelte'
  import { blobUrl, type ChatImage } from './chat-images'
  import type { PluginUI } from '../plugin-ui'
  import Icon from './Icon.svelte'

  let {image,request,remove}: {image:ChatImage;request:PluginUI['request'];remove?:()=>void} = $props()
  let url = $state('')
  let error = $state('')
  let root: HTMLDivElement
  onMount(() => {
    let active = true
    const observer = new IntersectionObserver(entries => {
      if (!entries[0].isIntersecting) return
      observer.disconnect()
      request<string>('image-preview',{id:image.id}).then(data => {
        if (active) url = blobUrl(data,'image/webp')
      }).catch(reason => error = String(reason))
    })
    observer.observe(root)
    return () => { active=false; observer.disconnect(); if (url) URL.revokeObjectURL(url) }
  })
</script>

<div class="attachment" title={error || image.name} bind:this={root}>
  {#if url}<img src={url} alt={image.name} />{:else if error}<small>Нет миниатюры</small>{/if}
  <span>{image.name}</span>
  {#if remove}<button class="accent-button" type="button" title="Убрать изображение" aria-label={'Убрать '+image.name} onclick={remove}><Icon name="close" size={14}/></button>{/if}
</div>

<style>
  .attachment { display:grid; position:relative; width:96px; min-height:70px; gap:3px; align-items:end; }
  img { width:96px; height:64px; object-fit:contain; border-radius:4px; background:var(--raised); }
  span { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; font-size:11px; }
  button { position:absolute; top:0; right:0; background:var(--surface); border:1px solid var(--border); }
</style>
