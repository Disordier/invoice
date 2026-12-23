<?xml version="1.0" encoding="UTF-8"?>
<!-- The "Completa" view: every field of the invoice that has a value. -->
<!-- Fragment: render.rs adds comune.xsl.inc and the end tag at compile time. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="html" encoding="UTF-8" indent="no"/>

  <xsl:template match="/">
    <html lang="it">
      <head>
        <title>Fattura elettronica - vista completa</title>
        <xsl:call-template name="style"/>
      </head>
      <body><xsl:apply-templates select="*/*[local-name()='FatturaElettronicaBody']"/></body>
    </html>
  </xsl:template>

  <xsl:template match="*[local-name()='FatturaElettronicaBody']">
    <xsl:variable name="header" select="../*[local-name()='FatturaElettronicaHeader']"/>
    <xsl:variable name="general" select="*[local-name()='DatiGenerali']"/>
    <article class="fattura">
      <xsl:call-template name="title"/>
      <xsl:call-template name="parties"/>
      <xsl:call-template name="representatives">
        <xsl:with-param name="header" select="$header"/>
      </xsl:call-template>
      <xsl:call-template name="reasons"/>
      <xsl:call-template name="references">
        <xsl:with-param name="nodes" select="$general/*[contains(' DatiOrdineAcquisto DatiContratto DatiConvenzione DatiRicezione DatiFattureCollegate DatiSAL DatiDDT FatturaPrincipale DatiFatturaRettificata ', concat(' ', local-name(), ' '))]"/>
      </xsl:call-template>
      <xsl:call-template name="lines"/>
      <xsl:call-template name="vat"/>
      <xsl:call-template name="charges"/>
      <xsl:call-template name="totals"/>
      <xsl:call-template name="payment"/>
      <xsl:apply-templates select="$general/*[local-name()='DatiTrasporto'][normalize-space()]" mode="transport"/>
      <xsl:for-each select="*[local-name()='DatiVeicoli'][normalize-space()]">
        <section class="veicoli">
          <h2>Veicolo</h2>
          <xsl:call-template name="fields">
            <xsl:with-param name="nodes" select="*"/>
          </xsl:call-template>
        </section>
      </xsl:for-each>
      <xsl:call-template name="attachments"/>
      <!-- Whatever has no place of its own, known to this stylesheet or not. -->
      <xsl:call-template name="other-fields">
        <xsl:with-param name="nodes" select="
          $general/*[local-name()='DatiGeneraliDocumento']/*[not(contains(' TipoDocumento Divisa Data Numero DatiRitenuta DatiBollo BolloVirtuale DatiCassaPrevidenziale ScontoMaggiorazione ImportoTotaleDocumento Arrotondamento Causale ', concat(' ', local-name(), ' ')))]
          | $general/*[not(contains(' DatiGeneraliDocumento DatiOrdineAcquisto DatiContratto DatiConvenzione DatiRicezione DatiFattureCollegate DatiSAL DatiDDT DatiTrasporto FatturaPrincipale DatiFatturaRettificata ', concat(' ', local-name(), ' ')))]
          | *[not(contains(' DatiGenerali DatiBeniServizi DatiVeicoli DatiPagamento Allegati ', concat(' ', local-name(), ' ')))]"/>
      </xsl:call-template>
      <xsl:call-template name="transmission">
        <xsl:with-param name="nodes" select="$header/*[not(contains(' CedentePrestatore RappresentanteFiscale CessionarioCommittente TerzoIntermediarioOSoggettoEmittente ', concat(' ', local-name(), ' ')))]"/>
      </xsl:call-template>
    </article>
  </xsl:template>

  <xsl:template name="representatives">
    <xsl:param name="header"/>
    <xsl:variable name="representative" select="$header/*[local-name()='RappresentanteFiscale'][normalize-space()]"/>
    <xsl:variable name="intermediary" select="$header/*[local-name()='TerzoIntermediarioOSoggettoEmittente'][normalize-space()]"/>
    <xsl:if test="$representative or $intermediary">
      <div class="parti">
        <xsl:if test="$representative">
          <section class="rappresentante">
            <h2>Rappresentante fiscale del cedente / prestatore</h2>
            <xsl:apply-templates select="$representative" mode="party"/>
          </section>
        </xsl:if>
        <xsl:if test="$intermediary">
          <section class="intermediario">
            <h2>Terzo intermediario o soggetto emittente</h2>
            <xsl:apply-templates select="$intermediary" mode="party"/>
          </section>
        </xsl:if>
      </div>
    </xsl:if>
  </xsl:template>

  <xsl:template match="*" mode="transport">
    <xsl:variable name="carrier" select="*[local-name()='DatiAnagraficiVettore'][normalize-space()]"/>
    <section class="trasporto">
      <h2>Trasporto</h2>
      <div class="gruppi">
        <xsl:if test="$carrier">
          <div>
            <h3>Vettore</h3>
            <xsl:apply-templates select="$carrier" mode="party"/>
          </div>
        </xsl:if>
        <div>
          <xsl:call-template name="fields">
            <xsl:with-param name="nodes" select="*[local-name()!='DatiAnagraficiVettore']"/>
          </xsl:call-template>
        </div>
      </div>
    </section>
  </xsl:template>

  <!-- The files themselves are never copied into the page. -->
  <xsl:template name="attachments">
    <xsl:variable name="files" select="*[local-name()='Allegati'][*[local-name()!='Attachment'][normalize-space()]]"/>
    <xsl:if test="$files">
      <section class="allegati">
        <h2>Allegati</h2>
        <table>
          <thead>
            <tr><th>Nome</th><th>Formato</th><th>Descrizione</th></tr>
          </thead>
          <tbody>
            <xsl:for-each select="$files">
              <tr>
                <td><xsl:apply-templates select="*[local-name()='NomeAttachment']" mode="value"/></td>
                <td><xsl:apply-templates select="*[local-name()='FormatoAttachment']" mode="value"/></td>
                <td>
                  <xsl:apply-templates select="*[local-name()='DescrizioneAttachment']" mode="value"/>
                  <xsl:call-template name="inline">
                    <xsl:with-param name="nodes" select="*[not(contains(' NomeAttachment FormatoAttachment DescrizioneAttachment Attachment ', concat(' ', local-name(), ' ')))]"/>
                  </xsl:call-template>
                </td>
              </tr>
            </xsl:for-each>
          </tbody>
        </table>
      </section>
    </xsl:if>
  </xsl:template>

  <xsl:template name="other-fields">
    <xsl:param name="nodes"/>
    <xsl:if test="$nodes[normalize-space()]">
      <section class="altri-dati-documento">
        <h2>Altri dati del documento</h2>
        <xsl:call-template name="fields">
          <xsl:with-param name="nodes" select="$nodes"/>
        </xsl:call-template>
      </section>
    </xsl:if>
  </xsl:template>

  <xsl:template name="transmission">
    <xsl:param name="nodes"/>
    <xsl:if test="$nodes[normalize-space()]">
      <section class="trasmissione">
        <h2>Dati di trasmissione</h2>
        <xsl:call-template name="fields">
          <xsl:with-param name="nodes" select="$nodes"/>
        </xsl:call-template>
      </section>
    </xsl:if>
  </xsl:template>

  <!-- Hooks of the shared part: every field it does not show by itself. -->

  <xsl:template name="party-details">
    <xsl:variable name="groups" select=". | *[contains(' DatiAnagrafici IdentificativiFiscali AltriDatiIdentificativi ', concat(' ', local-name(), ' '))]"/>
    <xsl:call-template name="fields">
      <xsl:with-param name="nodes" select="($groups | $groups/*[local-name()='Anagrafica'])/*[not(contains(' DatiAnagrafici IdentificativiFiscali AltriDatiIdentificativi Anagrafica IdFiscaleIVA CodiceFiscale Denominazione Nome Cognome Sede StabileOrganizzazione RappresentanteFiscale ', concat(' ', local-name(), ' ')))]"/>
    </xsl:call-template>
    <xsl:for-each select="$groups/*[local-name()='StabileOrganizzazione'][normalize-space()]">
      <h3>Stabile organizzazione</h3>
      <p><xsl:apply-templates select="." mode="address"/></p>
    </xsl:for-each>
    <xsl:for-each select="$groups/*[local-name()='RappresentanteFiscale'][normalize-space()]">
      <h3>Rappresentante fiscale</h3>
      <xsl:apply-templates select="." mode="party"/>
    </xsl:for-each>
  </xsl:template>

  <xsl:template name="line-details">
    <xsl:variable name="data" select="*[local-name()='AltriDatiGestionali'][normalize-space()]"/>
    <xsl:for-each select="*[local-name()='CodiceArticolo'][normalize-space()]">
      <xsl:variable name="type" select="*[local-name()='CodiceTipo'][normalize-space()]"/>
      <div class="nota">
        <span class="etichetta">
          <xsl:text>Codice articolo</xsl:text>
          <xsl:if test="$type"> (<xsl:apply-templates select="$type" mode="value"/>)</xsl:if>
          <xsl:text>:</xsl:text>
        </span>
        <xsl:text> </xsl:text>
        <span><xsl:apply-templates select="*[local-name()='CodiceValore']" mode="value"/></span>
      </div>
    </xsl:for-each>
    <xsl:call-template name="inline">
      <xsl:with-param name="nodes" select="*[not(contains(' NumeroLinea CodiceArticolo Descrizione Quantita UnitaMisura PrezzoUnitario ScontoMaggiorazione PrezzoTotale AliquotaIVA Natura AltriDatiGestionali Importo DatiIVA ', concat(' ', local-name(), ' ')))]"/>
    </xsl:call-template>
    <xsl:if test="$data">
      <div class="altri-dati">
        <div class="nota">Altri dati gestionali</div>
        <xsl:for-each select="$data">
          <xsl:call-template name="inline">
            <xsl:with-param name="nodes" select="*"/>
          </xsl:call-template>
        </xsl:for-each>
      </div>
    </xsl:if>
  </xsl:template>

  <xsl:template name="vat-details">
    <xsl:call-template name="inline">
      <xsl:with-param name="nodes" select="*[not(contains(' AliquotaIVA Natura ImponibileImporto Imposta EsigibilitaIVA ', concat(' ', local-name(), ' ')))]"/>
    </xsl:call-template>
  </xsl:template>

  <xsl:template name="payment-details">
    <xsl:call-template name="inline">
      <xsl:with-param name="nodes" select="*[not(contains(' ModalitaPagamento DataScadenzaPagamento ImportoPagamento IBAN ', concat(' ', local-name(), ' ')))]"/>
    </xsl:call-template>
  </xsl:template>

