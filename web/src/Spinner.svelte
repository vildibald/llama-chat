<!-- Turns while a model makes a picture. The text beside it says what is going on. -->
<span class="wheel" aria-hidden="true"></span>

<style>
  .wheel {
    display: inline-block;
    width: 1.25em;
    height: 1.25em;
    margin-right: 0.35em;
    border: 0.18em solid var(--track);
    border-top-color: var(--primary);
    border-radius: 50%;
    vertical-align: -0.3em;
    animation: turn 0.9s linear infinite;
  }

  @keyframes turn {
    to {
      transform: rotate(1turn);
    }
  }

  @keyframes fade {
    to {
      opacity: 0.3;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .wheel {
      animation: fade 1.6s ease-in-out infinite alternate;
    }
  }
</style>
