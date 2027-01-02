<template>
  <svg style="position: absolute; width: 0; height: 0; visibility: hidden" width="0" height="0">
    <filter id="ambient-light" y="-50%" x="-50%" width="200%" height="200%">
      <feGaussianBlur in="SourceGraphic" stdDeviation="40" result="blurred"/>
      <feColorMatrix type="saturate" in="blurred" values="4"/>
      <feComposite in="SourceGraphic" operator="over"/>
    </filter>
  </svg>
</template>