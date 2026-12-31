<script lang="ts">
  let { exporting, transfer }: {
    exporting: boolean;
    transfer: (passphrase: string) => void;
  } = $props();

  let passphrase = $state("");
  let confirmation = $state("");
  let error = $state("");

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (exporting && Array.from(passphrase.trim()).length < 12) {
      error = "Use at least 12 characters, excluding leading and trailing spaces.";
      return;
    }
    if (exporting && passphrase !== confirmation) {
      error = "The passphrases don’t match.";
      return;
    }
    transfer(passphrase);
    passphrase = confirmation = "";
  }
</script>

<form onsubmit={submit} autocomplete="off">
  {#if exporting}
    <p>Protect this .stash.age file, including previews, with a long, unique passphrase (at least 12 characters). The library and scheduled backups remain unencrypted.</p>
    <p><strong>Keep your passphrase safe.</strong> Stash can’t recover it.</p>
  {:else}
    <p>Enter the original passphrase, then choose a .stash.age file. Review the results before adding missing links. Existing links stay unchanged.</p>
  {/if}
  <label>Backup passphrase
    <input type="password" autocomplete="off" required bind:value={passphrase} />
  </label>
  {#if exporting}
    <label>Confirm passphrase
      <input type="password" autocomplete="off" required bind:value={confirmation} />
    </label>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
  <button class="primary" type="submit">{exporting ? "Choose save location" : "Choose encrypted file"}</button>
</form>
