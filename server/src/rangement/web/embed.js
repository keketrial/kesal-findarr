// Dans le cadre de Findarr (?embed=1) : sans le bandeau. Chargé avant l'affichage, pour que la page ne saute pas.
if (new URLSearchParams(location.search).has("embed")) document.documentElement.classList.add("embed");
