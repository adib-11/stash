<script lang="ts">
  import { devicePixelRatio } from "svelte/reactivity/window";
  import { pictureWidth, subscribePicture } from "./thumbnails";
  let { item } = $props();
  let pic = $state("");
  let width = $state(0);
  let height = $state(0);
  const size = $derived(pictureWidth(width, height, devicePixelRatio.current ?? 1));
  const id = $derived(item.id);
  const revision = $derived(item.pictureRevision);
  $effect(() => {
    pic = "";
    return subscribePicture(id, revision, size, (image) => (pic = image));
  });
</script>

<div bind:clientWidth={width} bind:clientHeight={height} class={"picture tone" + (item.id % 4) + (item.kind === "Post" ? " post" : "")}>
  {#if pic}<img src={pic} alt="" loading="lazy" decoding="async" />
  {:else}
    <div class="excerpt">
      <small>
        {item.kind === "Post"
          ? "𝕏  /  " + (item.title || item.domain)
          : item.domain}
      </small>
      <span>
        {item.description ||
          item.title ||
          item.notes ||
          (item.state === "working" ? "Fetching preview…" : item.url.split("?")[0])}
      </span>
    </div>
  {/if}
</div>

<style>
  .picture {
    container-type: inline-size;
  }
  .post {
    background: linear-gradient(135deg, #252830, #0c0d10);
  }
  .excerpt {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    justify-content: center;
    align-items: flex-start;
    gap: 3cqw;
    padding: 7cqw;
    text-align: left;
  }
  .excerpt small {
    font-size: clamp(10px, 3.6cqw, 17px);
    line-height: 1.25;
    color: #fff;
    opacity: 0.8;
    letter-spacing: 0;
    white-space: nowrap;
    max-width: 90%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .excerpt span {
    display: -webkit-box;
    line-clamp: 3;
    -webkit-line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font-size: clamp(11px, 5.2cqw, 24px);
    line-height: 1.28;
    letter-spacing: -0.02em;
  }
  @container (max-width:200px) {
    .excerpt span {
      line-clamp: 2;
      -webkit-line-clamp: 2;
    }
  }
</style>
