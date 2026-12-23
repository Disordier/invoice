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
      </xsl:call-template>
      <xsl:call-template name="lines"/>
      <xsl:call-template name="vat"/>
      <xsl:call-template name="charges"/>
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
        <xsl:for-each select="*[local-name()='CodiceArticolo'][normalize-space()]">
          <xsl:variable name="type" select="*[local-name()='CodiceTipo'][normalize-space()]"/>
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

