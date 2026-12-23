<?xml version="1.0" encoding="UTF-8"?>
<!-- The "Semplificata" view: what is needed to read an invoice as a business document. -->
<!-- Fragment: render.rs adds comune.xsl.inc and the end tag at compile time. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="html" encoding="UTF-8" indent="no"/>

  <xsl:template match="/">
    <html lang="it">
      <head>
        <title>Fattura elettronica - vista semplificata</title>
        <xsl:call-template name="style"/>
      </head>
      <body><xsl:apply-templates select="*/*[local-name()='FatturaElettronicaBody']"/></body>
    </html>
  </xsl:template>

  <xsl:template match="*[local-name()='FatturaElettronicaBody']">
    <article class="fattura">
      <xsl:call-template name="title"/>
      <xsl:call-template name="parties"/>
      <xsl:call-template name="reasons"/>
      <xsl:call-template name="references">
        <xsl:with-param name="nodes" select="*[local-name()='DatiGenerali']/*[contains(' DatiOrdineAcquisto DatiDDT DatiFattureCollegate DatiFatturaRettificata ', concat(' ', local-name(), ' '))]"/>
        <xsl:with-param name="lines" select="false()"/>
      </xsl:call-template>
      <xsl:call-template name="lines"/>
      <xsl:call-template name="vat"/>
      <xsl:call-template name="charges-table"/>
      <xsl:call-template name="totals"/>
      <xsl:call-template name="payment"/>
      <xsl:call-template name="attachments"/>
    </article>
  </xsl:template>

  <!-- Hooks of the shared part: the few fields needed to record or pay. -->

  <xsl:template name="party-details">
    <xsl:call-template name="fields">
      <xsl:with-param name="nodes" select="(. | *[local-name()='DatiAnagrafici'])/*[local-name()='RegimeFiscale']"/>
    </xsl:call-template>
  </xsl:template>

  <!-- The article codes take the place of the line number, when any line has one. -->
  <xsl:template name="line-lead-head">
    <xsl:param name="lines"/>
    <xsl:if test="$lines/*[local-name()='CodiceArticolo'][normalize-space()]"><th>Codice articolo</th></xsl:if>
  </xsl:template>

  <xsl:template name="line-lead-cell">
    <xsl:param name="lines"/>
    <xsl:if test="$lines/*[local-name()='CodiceArticolo'][normalize-space()]">
      <td class="codici">
        <!-- The type only tells the codes of a line apart: alone it is noise. -->
        <xsl:variable name="several" select="count(*[local-name()='CodiceArticolo'][normalize-space()]) &gt; 1"/>
        <xsl:for-each select="*[local-name()='CodiceArticolo'][normalize-space()]">
          <xsl:variable name="type" select="*[local-name()='CodiceTipo'][normalize-space() and $several]"/>
          <div>
            <xsl:if test="$type">
              <span class="etichetta"><xsl:apply-templates select="$type" mode="value"/></span>
              <xsl:text> </xsl:text>
            </xsl:if>
            <span><xsl:apply-templates select="*[local-name()='CodiceValore']" mode="value"/></span>
          </div>
        </xsl:for-each>
      </td>
    </xsl:if>
  </xsl:template>

  <xsl:template name="line-details"/>

  <!-- Without VAT the reason says more than a rate of zero. -->
  <xsl:template name="line-vat">
    <xsl:variable name="nature" select="normalize-space(*[local-name()='Natura'])"/>
    <xsl:choose>
      <xsl:when test="$nature and number(*[local-name()='AliquotaIVA']) = 0"><xsl:value-of select="$nature"/></xsl:when>
      <xsl:otherwise><xsl:apply-templates select="*[local-name()='AliquotaIVA']" mode="value"/></xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <!-- Withholding tax, stamp duty and social security fund, one row each. -->
  <xsl:template name="charges-table">
    <xsl:variable name="charges" select="*[local-name()='DatiGenerali']/*[local-name()='DatiGeneraliDocumento']/*[contains(' DatiRitenuta DatiBollo DatiCassaPrevidenziale BolloVirtuale ', concat(' ', local-name(), ' '))][normalize-space()]"/>
    <xsl:if test="$charges">
      <section class="oneri">
        <h2>Ritenuta, bollo e cassa previdenziale</h2>
        <table>
          <thead>
            <tr><th>Voce</th><th>Tipo</th><th class="num">Aliquota</th><th class="num">Importo</th></tr>
          </thead>
          <tbody>
            <xsl:for-each select="$charges">
              <xsl:variable name="name" select="local-name()"/>
              <tr>
                <td>
                  <xsl:choose>
                    <xsl:when test="$name='BolloVirtuale' or *[local-name()='BolloVirtuale'][normalize-space()]">Bollo virtuale</xsl:when>
                    <xsl:otherwise><xsl:apply-templates select="." mode="label"/></xsl:otherwise>
                  </xsl:choose>
                </td>
                <td class="descrizione">
                  <xsl:apply-templates select="*[local-name()='TipoRitenuta' or local-name()='TipoCassa']" mode="value"/>
                  <xsl:call-template name="inline">
                    <xsl:with-param name="nodes" select="*[contains(' CausalePagamento ImponibileCassa AliquotaIVA Natura Ritenuta ', concat(' ', local-name(), ' '))]"/>
                  </xsl:call-template>
                </td>
                <td class="num"><xsl:apply-templates select="*[local-name()='AliquotaRitenuta' or local-name()='AlCassa']" mode="value"/></td>
                <td class="num"><xsl:apply-templates select="*[local-name()='ImportoRitenuta' or local-name()='ImportoContributoCassa' or local-name()='ImportoBollo']" mode="value"/></td>
              </tr>
            </xsl:for-each>
          </tbody>
        </table>
      </section>
    </xsl:if>
  </xsl:template>

  <xsl:template name="vat-details">
    <xsl:call-template name="inline">
      <xsl:with-param name="nodes" select="*[local-name()='RiferimentoNormativo']"/>
    </xsl:call-template>
  </xsl:template>

  <xsl:template name="payment-details">
    <xsl:call-template name="inline">
      <xsl:with-param name="nodes" select="*[local-name()='Beneficiario' or local-name()='IstitutoFinanziario' or local-name()='BIC']"/>
    </xsl:call-template>
  </xsl:template>

